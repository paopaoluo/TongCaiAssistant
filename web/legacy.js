'use strict';
// Never executes programs, macros or operating-system configuration contained in a source directory.
function installLegacy(IO,T){
 const {code,trim,copy}=T;
 const sourceNames={formal:'正式材料表',final:'最终材料表',draft:'管段材料表',tags:'管段表',listing:'管段明细表'};
 const support=['管段划分表','管件定义表','物料名称表','阀门选用表','压力等级表','管道特性表','总材料表','管道壁厚表','螺栓螺母表','伴热管径对应表','保温厚度表','管道防腐表','设备保温条件','管道隔热材料表','管道防腐面积表','设备隔热材料表','总材料系数表'];
 const allowed=new Set([...Object.values(sourceNames),...support]);
 const mapOldRow=(k,r)=>{
  const aliases={物料代号:'物料名称',介质状态:'状态',工作压力:'工作表压',设计压力:'设计表压',压力管道代号:'YLGDDH',试验介质:'试压介质'};
  return Object.fromEntries(T.fields[k].map(key=>[key,trim(r[key]??r[aliases[key]]??(key==='压力管道代号'?r.压力代号:''))]));
 };
 const skipName=n=>!/\.dbf$/i.test(n)||/^(?:FOXUSER|材料统计_APP|LSBA?\d+|TMP\d*|TEMP\d*|挽救管段材料表|临时管段表|伴热临时表|11)\.dbf$/i.test(n);
 const stem=n=>n.replace(/^.*[\\/]/,'').replace(/\.dbf$/i,'');
 // Load material definitions only. Never add project rows or fall back to a demo table.
 function readLibraryPack(files){
  if(files.length>700||files.reduce((t,f)=>t+(f.bytes?.byteLength||0),0)>60000000)throw Error('材料库最多 700 个文件和 60 MB');
  const seen=new Set(),notes=[];
  const db={id:'custom',name:'自有 DBF 材料库',revision:'项目自备',grades:[],pipes:[],bolts:[],gaskets:[],tracing:[]};
  const tables={grades:[],pipes:[],bolts:[]};
  const hasKeys=(fields,keys)=>keys.every(k=>fields.includes(k));
  for(const file of files){
   if(skipName(file.name))continue;
   const name=stem(file.name),token=code(name);
   if(seen.has(token))throw Error('同名 DBF 请分开导入：'+name);
   seen.add(token);
   const grades=token==='管件定义表',tracing=token==='伴热管径对应表';
   if(!grades&&!tracing&&allowed.has(name))continue;
   let kind='',rows=[];
   try{
    rows=IO.dbf(file.bytes,file.name,true,fields=>{
     if(grades){
      if(!hasKeys(fields,T.fields.grades))throw Error('管件定义表缺少必要字段');
      kind='grades';
     }else if(tracing){
      if(!hasKeys(fields,['DN1','DN2']))throw Error('伴热管径对应表需要 DN1、DN2');
      kind='tracing';
     }else kind=['bolts','pipes'].find(k=>hasKeys(fields,T.fields[k].slice(1)))||'';
     return !!kind;
    });
   }catch(e){
    if(grades||tracing||kind)throw Error(name+' 读取失败。'+e.message);
    notes.push(name+' 格式未识别，已跳过');continue;
   }
   if(!rows.length)continue;
   if(kind==='tracing'){
    db.tracing=rows.filter(x=>Number(x.DN1)>0&&Number(x.DN2)>0).map(x=>({DN1:x.DN1,DN2:x.DN2,记录号:x['#']}));
   }else for(const row of rows)tables[kind].push({...row,表名:name});
  }
  if(!tables.grades.length)throw Error('请选择有效的管件定义表.dbf 及配套规格表');
  for(const k of ['grades','pipes','bolts']){
   if(!tables[k].length)continue;
   T.mergeTable({db},k,tables[k]);
   db[k].forEach((x,i)=>x.记录号=tables[k][i]['#']);
  }
  return {db,notes};
 }
 function openBusiness(files){
  const map=new Map(),notes=[],tables=Object.create(null);
  let ignored=0,size=0;
  for(const file of files){
   if(skipName(file.name)){ignored++;continue}
   const key=code(stem(file.name));if(map.has(key))throw Error('存在同名 DBF，请每次只选一个工程目录：'+key);
   map.set(key,file);
  }
  function fetch(name,required=false){
   const file=map.get(code(name));if(!file)return [];
   try{
    size+=file.bytes.byteLength;if(size>60000000)throw Error('DBF 总大小超过 60 MB');
    const rows=IO.dbf(file.bytes,file.name,true);tables[name]=rows;return rows;
   }catch(e){if(required)throw Error(file.name+' 无法读取：'+e.message);notes.push(file.name+' 已跳过。'+e.message);return []}
  }
  for(const k of allowed)fetch(k);
  const menuRows=t=>t?.map(q=>q.名称).filter(q=>q&&q!=='无')||[];
  const specs=new Map();
  for(const [k,col,ref] of [['pipes','管子壁厚表','管道壁厚表'],['bolts','螺栓螺母表','螺栓螺母表']]){
   const requested=[...menuRows(tables[ref]),...(tables.管件定义表||[]).map(r=>r[col])];
   const index=new Set();
   for(const table of requested){
    if(!table||table==='无'||index.has(code(table)))continue;
    index.add(code(table));
    const f=map.get(code(table));if(!f)continue;
    const refname=stem(f.name);
    if(allowed.has(refname))continue;
    const data=fetch(refname);
    if(data.length&&data.every(r=>T.fields[k].slice(1).every(c=>Object.hasOwn(r,c))))
      specs.set(code(refname),{k,name:refname,rows:data.map(r=>({表名:refname,...r}))});
    else notes.push(refname+' 为空或列不完整，未作为口径库');
   }
  }
  const layout=tables.管段划分表?.[0],ord=T.order.slice();
  if(layout){
   const fields=['物料代号','管道编号','公称直径','管道等级','隔热代号'],pos=fields.map(k=>Number(layout[k]));
   if(pos.every(x=>Number.isInteger(x)&&x>=1&&x<=5)&&new Set(pos).size===5)pos.forEach((x,i)=>ord[x-1]=T.order[i]);
   else notes.push('管段划分表位置无效，使用默认五段顺序');
  }
  const by={};
  for(const [key,name] of Object.entries(sourceNames)){
   const rr=tables[name];if(!rr?.length)continue;
   const seen=new Map(),rows=[],invalid=[],orphans=[];let current='',duplicates=0;
   for(const row of rr){
    const cat=code(row.排序号);
    if(key==='final'&&cat==='1A'){current=trim(row.名称);continue}
    if(cat==='1A')continue;
    const tag=key==='final'?current:trim(row.管段编号);
    const parsed=T.parts(tag,ord);
    if(parsed.error){invalid.push('#'+row['#']+' '+(tag||'无标题')+' '+parsed.error);continue}
    if(key==='tags'||key==='listing'){
     if(seen.has(parsed.tag)){duplicates++;continue}
    }else if(!Object.hasOwn(T.internal,cat)){
     orphans.push('#'+row['#']+' '+tag+' 未知行类别 '+(cat||'空白'));continue;
    }
    seen.set(parsed.tag,parsed);rows.push({tag:parsed.tag,cat:T.internal[cat]||'',row,rawTag:tag});
   }
   if(seen.size)by[key]={title:name,segments:seen.size,lines:rows,physical:rr.length,duplicates,invalid,orphans};
   else notes.push(name+' 没有合法管号，已跳过 '+(invalid.length+orphans.length)+' 条');
  }
  if(!Object.keys(by).length)throw Error('没有可用的管段表、管段材料表、正式材料表或最终材料表。临时表不会参与导入。'+notes.slice(0,3).join(' '));
  return {tables,by,order:ord,specs,notes,ignored,count:files.length};
 }
 const tagmap=(arr,key)=>new Map((arr||[]).map(x=>[code(x[key]),x]));
 function baseLibrary(p,batch){
  const t=batch.tables,db=p.db;
  if(t.管件定义表?.length){
   if(!t.管件定义表.every(x=>T.fields.grades.every(k=>Object.hasOwn(x,k))))throw Error('管件定义表结构与已验证的 20 字段不一致，请先只导入材料并选定库');
   db.grades=[];T.mergeTable(p,'grades',t.管件定义表);
   db.grades.forEach((r,i)=>r.记录号=t.管件定义表[i]['#']);
   db.name='原工程定义 · '+db.name+' 补表';db.incoming=true;
  }
  for(const k of ['pipes','bolts']){
   const matching=[...batch.specs.values()].filter(s=>s.k===k);
   const replacing=new Set(matching.map(x=>code(x.name)));
   db[k]=db[k].filter(r=>!replacing.has(code(r.表名)));
   const combined=matching.flatMap(x=>x.rows),start=db[k].length;
   if(combined.length){
    T.mergeTable(p,k,combined);
    for(let i=0;i<combined.length;i++)db[k][i+start].记录号=combined[i]['#'];
   }
  }
  const names=['物料名称表','阀门选用表','压力等级表'];
  for(const [i,k] of ['media','valves','conditions'].entries())if(t[names[i]]?.length){
   const incoming=t[names[i]].map(r=>mapOldRow(k,r));
   T.mergeTable(p,k,incoming);
  }
  if(t.伴热管径对应表?.length)db.tracing=t.伴热管径对应表.filter(v=>Number(v.DN1)>0&&Number(v.DN2)>0).map(v=>({DN1:v.DN1,DN2:v.DN2,记录号:v['#']}));
 }
 function attachConditions(p,t){
  const cond=t.设备保温条件||[];
  p.equipment=cond.filter(v=>v.设备位号&&v.设备位号!=='设备位号').map(v=>({
    设备位号:v.设备位号,设备名称:v.设备名称||'',直径:v.直径MM||'',直筒高度:v.直筒高度MM||'',
    椭圆封头:v.BWFTGS||'',平封头:v.BWPGGS||'',台数:v.设备台数||'',保温代号:v.保温代号||'',保温厚度:v.保温厚度MM||'',介质温度:v.介质温度||'',封头保温面积:''}));
  const t1=t.保温厚度表?.[0],c=t.管道防腐表?.[0];
  if(t1){
   const dest={hname:'BWCLMC',cname:'BLCLMC',h1:'DN1',h2:'DN2',c1:'DNC1',c2:'DNC2',ehot:'SBBWCLMC',ecold:'SBBLCLMC',ecover:'SBBHCMC',pcover:'GDBHCMC',pcoat:'GDBHCHD',ecoat:'SBBHCHD'};
   for(let j=1;j<=3;j++){dest['ht'+j]='保温厚度'+j;dest['ct'+j]='保冷厚度'+j}
   p.thermal=Object.fromEntries(Object.entries(dest).map(([key,v])=>[key,trim(t1[v])]));
  }
  if(c){
   const applied=new Map((t.管道防腐面积表||[]).map(v=>[code(v.管道代号),v]));
   p.paint={primer:trim(c.FXDQMC),finish:trim(c.面漆名称),primerRate:trim(c.底漆单耗),finishRate:trim(c.面漆单耗),rateUnit:'g',primerLayers:trim(c.底漆层数),finishLayers:trim(c.面漆层数),allPaint:false,
    lines:p.lines.filter(l=>applied.has(l.tag)).map(l=>l.id),skipInsulatedFinish:true};
  }
 }

 function importBusiness(batch,{stage='formal',edition='installed',name='原工程导入',useTables=true,takeoff=T.defaultPolicy,conditions=true}={}){
  const src=batch.by[stage],tabs=batch.tables;
  if(!src)throw Error('所选阶段不可用');
  const p=T.newProject(name,edition,takeoff);p.order=batch.order.slice();
  const warnings=[...batch.notes,...src.invalid,...src.orphans];
  if(useTables)baseLibrary(p,batch);
  const index=T.lookup(p),isList=stage==='tags'||stage==='listing';
  const unique=new Map(src.lines.map(r=>[r.tag,r]));
  if(unique.size>30000)throw Error('超过单工程 30,000 段上限');
  T.insert(p,[...unique.keys()].map(tag=>({...T.parts(tag,p.order),state:'ok'})));
  const lineMap=tagmap(p.lines,'tag');
  if(!isList){
   const grouped=new Map();for(const t of src.lines){if(!grouped.has(t.tag))grouped.set(t.tag,[]);grouped.get(t.tag).push(t)}
   for(const [tag,arr] of grouped){
    const l=lineMap.get(tag);l.items=[];
    const lead=arr.find(x=>x.cat==='AGZ')||arr[0];l.start=trim(lead.row.起始点);l.end=trim(lead.row.终点);
    const parents=arr.filter(x=>x.cat==='FFL');
    for(const {cat,row:v} of arr){
     const dn=trim(v.公称直径)||l.dn,grade=code(v.管道等级)||l.grade;
     const child=['GSK','BLT','NUT'].includes(cat);
     const related=child&&parents.filter(q=>(trim(q.row.公称直径)||l.dn)===dn&&(code(q.row.管道等级)||l.grade)===grade);
     if(child&&stage!=='draft'&&related.length){
      if(related.length!==1)warnings.push(tag+' 配套来源有多个候选，按法兰行重算并保留原行用于比较');
      continue;
     }
     let it=T.item(cat);it.sourceRow=v['#'];it.sourceStage=stage;
     const rawQty=trim(v.数量);
     it.qty=/^\d+\.0+$/.test(rawQty)&&cat!=='AGZ'?String(Number(rawQty)):rawQty;
     it.unit=trim(v.单位)||(cat==='FFL'?'个':it.unit);
     if(/^[1-9]\d{0,4}$/.test(dn)){if(dn!==l.dn)it.dn=dn}else{it.dn=dn;warnings.push(tag+' 第 '+v['#']+' 行 DN 非数值，需手工核实')}
     if(grade!==l.grade)it.grade=grade;
     const base=T.resolve(l,it,index);
     const norm=x=>code(T.normalize(x)).replace(/\s+/g,'');
     const same=(a,b)=>norm(a)===norm(b);
     const name=trim(v.名称),spec=trim(v.技术规格),material=trim(v.材料),remark=trim(v.备注);
     if(name&&!same(name,base.name))it.name=name;
     if(spec&&!same(spec,base.spec)&&!(cat==='CWT'&&same(spec,index.grade(grade)?.弯头代号)))it.spec=spec;
     if(material&&material!==base.material)it.material=material;
     if(remark&&!same(remark,base.standard)){
      if(stage!=='draft'&&!base.standard)it.standard=remark;else it.note=remark;
     }
     if(trim(v.PN)&&code(v.PN)!==code(base.pn))it.pn=trim(v.PN);
     if(trim(v.单重))it.weight=trim(v.单重);
     it.originalName=name;it.originalSpec=spec;it.originalQty=rawQty;
     l.items.push(it);
    }
   }
  }
  if(conditions)attachConditions(p,tabs);
  const stages={};
  for(const n of ['draft','formal','final']){
   if(!batch.by[n])continue;
   const group=[];
   for(const {tag,cat,row:x} of batch.by[n].lines){
    if(!lineMap.has(tag))continue;
    group.push({tag,cat,row:x['#'],qty:trim(x.数量),unit:trim(x.单位),grade:trim(x.管道等级),dn:trim(x.公称直径),name:trim(x.名称),spec:trim(x.技术规格),material:trim(x.材料),remark:trim(x.备注)});
   }
   stages[n]=group;
  }
  const features=[];
  for(const r of (tabs.管道特性表||[])){
   const l=lineMap.get(code(r.管段号));if(!l)continue;
   features.push({tag:l.tag,row:r['#'],start:r.起点||'',end:r.终点||'',grade:r.YLGDDH||'',note:r.备注||'',tail:r.流程尾号||''});
   const fields=['焊缝检测','泄漏试验','清洗介质','内外防护','流程尾号','隔热材料','隔热厚度','备注','设计压力','试验压力','试压介质','工作表压','设计温度','工作温度','介质名称','介质状态','YLGDDH'];
   const names={YLGDDH:'压力管道代号',试压介质:'试验介质',工作表压:'工作压力'};
   const v=Object.fromEntries(fields.filter(k=>Object.hasOwn(r,k)).map(k=>[names[k]||k,r[k]]));
   if(Object.keys(v).length&&conditions)(p.features??={})[l.id]=v;
  }
  const oldTotal=(tabs.总材料表||[]).filter(x=>Object.hasOwn(T.internal,x.排序号)).map(x=>({row:x['#'],cat:T.internal[x.排序号],name:x.名称||'',spec:x.技术规格||'',material:x.材料||'',unit:x.单位||'',remark:x.备注||'',qty:x.数量||''}));
  p.legacy={version:1,stage,title:src.title,stages,features,oldTotal,warnings,duplicates:src.duplicates,usedTables:!!useTables,
   inputCount:src.lines.length,applyConditions:conditions,ignored:batch.ignored,profiles:Object.fromEntries(Object.entries(batch.by).map(([k,v])=>[k,{title:v.title,segments:v.segments,count:v.lines.length}]))};
  if(JSON.stringify(p).length>24500000)throw Error('含对照记录的工程超过容量，请选择单阶段文件或分项目导入');
  T.restore(JSON.stringify(p));return p;
 }
 function compareLegacy(p,r,warn){
  const {stages,features,oldTotal,warnings,stage}=p.legacy;
  const key=x=>[x.tag,x.cat,x.grade,x.dn].join('|');
  const indexed=data=>{
   const ret=new Map();
   for(const x of data||[]){const k=key(x);if(!ret.has(k))ret.set(k,[]);ret.get(k).push(x)}
   return ret;
  };
  const dm=indexed(stages.draft),fm=indexed(stages.formal),lm=indexed(stages.final),shown=indexed(r.usable.filter(x=>x.lineId));
  const m=new Map(p.lines.map(l=>[l.tag,l]));
  const toNum=x=>Number(x?.qty||0),sum=rows=>rows.reduce((s,q)=>s+toNum(q),0);
  const match=(q,o)=>q&&o&&T.code(T.normalize(q.name))===T.code(T.normalize(o.name));
  const norm=x=>T.code(T.normalize(x)).replace(/\s+/g,'');
  const tk=x=>JSON.stringify([x.cat,norm(x.name),norm(x.spec),norm(x.material||x.strength),x.unit,norm(x.remark??[x.standard,x.note].filter(Boolean).join(' '))]);
  const totals=new Map(),info=[];
  for(const row of r.usable.filter(x=>x.lineId)){
   const k=tk(row);totals.set(k,(totals.get(k)||0)+row.qty);
  }
  const oldGroups=new Map();
  for(const q of oldTotal){
   const code=tk(q),group=oldGroups.get(code)||{qty:0,rows:[]};
   group.qty+=toNum(q);group.rows.push(q.row);oldGroups.set(code,group);
  }
  for(const q of oldTotal){
   const key=tk(q),n=totals.get(key)??null,group=oldGroups.get(key);
   if(group.rows.length===1){
    info.push({...q,now:n,same:n!=null&&Math.abs(n-toNum(q))<1e-7});continue;
   }
   const first=group.rows[0]===q.row,equal=n!=null&&Math.abs(n-group.qty)<1e-7;
   const reason=first?'同组 '+group.rows.length+' 行合计 '+Number(group.qty.toFixed(4))+(equal?'，合计相符，逐行待核':'，合计不符'):'同组参见第 '+group.rows[0]+' 行';
   info.push({...q,now:first?n:null,same:false,reason});
   if(first)warn(null,null,'LEGACY_DUPLICATE_TOTAL',q.name+' 旧总表同组行号 '+group.rows.join('、')+'。'+reason,'review');
  }
  const out={versions:{formal:stages.formal?.length??null,final:stages.final?.length??null,draft:stages.draft?.length??null},missing:[],baseChanges:[],incomp:[],ambiguous:[],diffs:[],endpointConflicts:0,totals:info,sameTotals:info.filter(x=>x.same).length,trace:new Map()};
  const imported=new Map();
  for(const line of p.lines)for(const it of line.items){
   if(it.sourceRow && it.sourceStage===stage){
    const k=String(it.sourceRow);if(!imported.has(k))imported.set(k,[]);
    imported.get(k).push({line,it});
   }
  }
  const directMatch=(origin,tag,cat)=>{
   if(origin?.length!==1)return null;
   const candidates=imported.get(String(origin[0].row));
   if(candidates?.length!==1)return null;
   const {line,it}=candidates[0];
   return line.tag===tag&&it.cat===cat?it:null;
  };
  const detail=(a)=>a?.map(t=>t.qty===''?'空白':t.qty).join(' + ')||'无此行';
  const idxs=a=>a?.map(x=>x.row).join(',')||'—';
  const keys=new Set([...dm.keys(),...fm.keys(),...lm.keys(),...shown.keys()]);
  for(const k of keys){
   const d=dm.get(k),f=fm.get(k),v=lm.get(k),n=shown.get(k);
   const x=f?.[0]||d?.[0]||v?.[0]||n?.[0],l=m.get(x.tag);
   const tr={tag:x.tag,cat:x.cat,dn:x.dn,grade:x.grade,name:x.name,draft:detail(d),formal:detail(f),final:detail(v),now:detail(n),rows:[idxs(d),idxs(f),idxs(v)].join(' / '),flag:''};
   if(!out.trace.has(x.tag))out.trace.set(x.tag,[]);
   out.trace.get(x.tag).push(tr);
   const mark=label=>{tr.flag=tr.flag?tr.flag+'；'+label:label};
   if([d,f,v,n].some(a=>a?.length>1)){
    out.ambiguous.push(tr);mark('同类多行，按组对照');
   }
   if(d&&f&&Math.abs(sum(d)-sum(f))>1e-6){out.baseChanges.push(tr);mark('底稿与正式量不同')}
   const lost=stages.final?.length&&f&&sum(f)>0&&!v;
   const recovered=lost&&stage==='final'&&n&&['BLT','NUT'].includes(x.cat);
   if(lost){
    mark(recovered?'按库补回，原最终缺行':'原最终表缺行');out.missing.push(tr);
    warn(l,{id:n?.[0]?.id||'',cat:x.cat},'LEGACY_LOSS',T.categories[x.cat]+' 在原正式表有 '+sum(f)+'，原最终表未见，请核是否删行','review');
   }else if(f&&v&&Math.abs(sum(f)-sum(v))>1e-6){
    mark('原正式与最终量不同');
    warn(l,{id:n?.[0]?.id||'',cat:x.cat},'LEGACY_FINAL_QTY',T.categories[x.cat]+' 原正式量 '+sum(f)+'，原最终量 '+sum(v)+'，请复核','review');
   }
   const origin=stage==='draft'?d:stage==='final'?v:stage==='formal'?f:null;
   const item=directMatch(origin,x.tag,x.cat);
   if(origin&&sum(origin)>0){
    if(!n||Math.abs(sum(n)-sum(origin))>1e-6){
     out.incomp.push(tr);mark('重算量有差异');
     warn(l,{id:n?.[0]?.id||item?.id||'',cat:x.cat},'REPLAY_QTY',T.categories[x.cat]+' 重算数量与导入阶段不符，请核对');
    }
    if(origin.length===1&&n?.length===1){
     const a=origin[0],b=n[0],changed=[];
     if(!match(a,b))changed.push('名称');
     if(stage!=='draft'){
      if(norm(a.spec)!==norm(b.spec))changed.push('规格');
      if(norm(a.material)!==norm(b.material||b.strength))changed.push('材质或等级');
      if(norm(a.unit)!==norm(b.unit))changed.push('单位');
      if(norm(a.remark)!==norm([b.standard,b.note].filter(Boolean).join(' ')))changed.push('标准或备注');
     }
     if(changed.length){out.diffs.push(tr);mark(changed.join('、')+'有差异')}
    }
   }else if(n&&sum(n)>0&&!recovered&&['formal','final','draft'].includes(stage)){
    const label=origin?(origin.every(t=>!trim(t.qty))?'原空白改为正量':'原零量改为正量'):'本次新增正量';
    mark(label);
    warn(l,{id:n[0].id||'',cat:x.cat},'REPLAY_ADDED',T.categories[x.cat]+' '+label+' '+sum(n)+'，请复核','review');
   }else if(item&&!n){
    const before=trim(origin[0].qty),now=trim(item.qty);
    if(!before&&now&&Number(now)===0){mark('原空白改为零');tr.now='明确为零'}
    if(before&&Number(before)===0&&!now){mark('原零量改为空白');tr.now='待确认'}
   }
  }
  r.legacyConditions=[];out.pressureConflicts=0;
  const fresh=tagmap(r.allFeatures,'tag');
  for(const x of features){
   const l=m.get(x.tag);if(!l)continue;
   const mismatch=x.start!==l.start||x.end!==l.end;
   const expected=trim(r.index.condition(l.media,l.grade)?.压力管道代号);
   const conflict=expected!==x.grade;
   if(mismatch)out.endpointConflicts++;
   if(conflict)out.pressureConflicts++;
   r.legacyConditions.push([x.tag,x.row,l.start,l.end,x.start,x.end,mismatch?'不同':'吻合',expected,x.grade,fresh.get(x.tag)?.压力管道代号||'',conflict?'不同':'吻合']);
  }
  if(out.pressureConflicts)warn(null,null,'LEGACY_PRESSURE',out.pressureConflicts+' 段工况候选与历史特性表代号不同。请在原表工况对照中核实，空白不等于非压力管道。','review');
  for(const [qty,msg] of [[out.baseChanges.length,'行原底稿与正式表数量不同，已按单一来源导入'],[out.endpointConflicts,'段端点与原特性表不同，保留所选材料阶段值'],[out.ambiguous.length,'组为同类多行，请查看来源'],[out.diffs.length,'行名称、规格、材质、单位或标准有差异'],[p.legacy.duplicates,'条重复管号已跳过']])if(qty)warn(null,null,'LEGACY_REVIEW',qty+' '+msg,'review');
  for(const msg of warnings.slice(0,50))warn(null,null,'LEGACY_FILE',msg,'review');
  if(warnings.length>50)warn(null,null,'LEGACY_WARNINGS','导入提示共 '+warnings.length+' 条。完整内容在旧表对账。','review');
  r.archive=out;
 }
 Object.assign(IO,{mapOldRow,skipName,readLibraryPack,openBusiness,importBusiness,sourceNames});
 T.compareLegacy=compareLegacy;
}
if(typeof module!=='undefined')module.exports=installLegacy;
else installLegacy(TableIO,MTO);

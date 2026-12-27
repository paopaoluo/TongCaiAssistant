'use strict';
const MTO = {};
if (typeof module !== 'undefined') module.exports=MTO;
else globalThis.MTO=MTO;
(function(T){
 const categories={AGZ:'管道',BFM:'阀门',CWT:'弯头',DGJ:'大小头及三通',EQT:'其他管件',FFL:'法兰',GSK:'垫片',BLT:'螺栓及螺柱',NUT:'螺母',PINS:'管道绝热',EINS:'设备绝热',COAT:'管道防腐'};
 const order=['media','seq','dn','grade','ins'];
 const names={media:'物料代号',seq:'管段序号',dn:'公称直径',grade:'管道等级',ins:'保温代号'};
 const uid=()=>Array.from(crypto.getRandomValues(new Uint8Array(12)),v=>v.toString(16).padStart(2,'0')).join('');
 const trim=x=>String(x??'').trim();
 const code=x=>trim(x).toUpperCase();
 const copy=x=>JSON.parse(JSON.stringify(x));
 function project(name,db){
  return {format:'tongcai-project',version:1,id:uid(),name:trim(name)||'未命名工程',no:'',designer:'',revision:'A',updated:new Date().toISOString(),
    db:copy(db),media:[],valves:[],conditions:[],lines:[],extra:[],order:order.slice(),factors:{},sample:false};
 }
 function item(cat='AGZ'){
  return {id:uid(),cat,qty:'',dn:'',grade:'',name:'',spec:'',material:'',standard:'',pn:'',note:'',unit:cat==='AGZ'?'m':cat==='FFL'?'片':'个',joints:'',gasket:'',boltConfirmed:false};
 }
 function parts(txt,ordering=order){
  if(!Array.isArray(ordering)||ordering.length!==5||order.some(k=>!ordering.includes(k)))throw Error('各字段位置只能选择一次');
  const raw=code(txt).replace(/[－–—−‑]/g,'-').replace(/\s*-\s*/g,'-');
  const seg=raw.split('-');
  if(seg.length===4)seg.splice(ordering.indexOf('ins'),0,'');
  if(seg.length!==5)return {error:'需含 4 或 5 段，检查分隔符'};
  const obj={};order.forEach(k=>{obj[k]=seg[ordering.indexOf(k)]});
  if(!/^[A-Z0-9_.$/一-龥]+$/.test(obj.media)||!/^[A-Z0-9_.$/一-龥]+$/.test(obj.seq)
    ||!/^[A-Z0-9_.$/一-龥]+$/.test(obj.grade)||!/^[A-Z0-9_.$/一-龥]*$/.test(obj.ins))return {error:'代号为空或包含特殊字符'};
  if(order.some(k=>obj[k].length>70))return {error:'字段超过 70 字符'};
  const n=obj.dn.replace(/^DN\s*/,'');
  if(!/^\d{1,5}$/.test(n)||Number(n)===0)return {error:'公称直径需为正整数'};
  obj.dn=String(Number(n));
  obj.tag=ordering.map(k=>obj[k]).filter(Boolean).join('-');
  return obj;
 }
 const identity=l=>order.map(k=>code(l[k])).join('|');
 function preview(p,text,ordering=p.order){
  const known=new Set(p.lines.map(identity));
  const grades=new Set(p.db.grades.map(g=>code(g.管道等级)));
  const rows=String(text).replace(/^\uFEFF/,'').split(/\r\n?|\n/).map(trim).filter(Boolean);
  if(rows.length>30000)throw Error('每批最多读取 30,000 行，请分批导入');
  return rows.map((raw,i)=>{
   const s=raw.split(/\t|,/).map(x=>x.trim().replace(/^"(.*)"$/,'$1'));
   const r=parts(s[0],ordering);
   if(r.error)return {index:i+1,raw,state:'invalid',reason:r.error};
   const key=identity(r);
   const dup=known.has(key); known.add(key);
   const state=dup?'duplicate':grades.has(r.grade)?'ok':'unknown';
   return {...r,index:i+1,raw,start:s[1]||'',end:s[2]||'',state,reason:{duplicate:'已存在相同管号',ok:'可导入',unknown:'等级未建，可导入待补'}[state]};
  });
 }
 function insert(p,rows){
  const existing=new Set(p.lines.map(identity));let added=[];
  for(const r of rows){
   if(!['ok','unknown'].includes(r.state)||existing.has(identity(r)))continue;
   existing.add(identity(r));
   const l={id:uid(),tag:r.tag,media:r.media,seq:r.seq,dn:r.dn,grade:r.grade,ins:r.ins,start:r.start||'',end:r.end||'',note:'',
    items:T.template(p)};
   p.lines.push(l);added.push(l);
  }
  return added;
 }
 function template(p){
  return (p.formatting==='original'?['BFM','AGZ','CWT','FFL']:['AGZ','BFM','CWT','FFL']).map(cat=>{
   const x=item(cat);if(cat==='FFL'&&p.formatting==='original')x.unit='个';return x;
  });
 }
 T.template=template;
 function amend(p,id,text){
  const l=p.lines.find(x=>x.id===id),v=parts(text,p.order);
  if(!l||v.error)throw Error(v.error||'未找到管段');
  if(p.lines.some(x=>x.id!==id&&identity(v)===identity(x)))throw Error('相同管号已存在');
  Object.assign(l,v);
 }
 Object.assign(T,{categories,order,names,uid,trim,code,copy,project,item,parts,preview,insert,amend,identity});
})(MTO);

(function(T){
 const {trim,code}=T, grades='管道等级';
 const validCount=v=>/^\d{1,7}$/.test(trim(v));
 const validLength=v=>/^\d{1,7}(?:\.\d{1,3})?$/.test(trim(v));
 const precision=v=>/^\d{1,7}(?:\.\d{1,4})?$/.test(trim(v));
 const countUnit=u=>['根','套','个','片','只','台','件','组','支','对','副','块'].includes(u);
 const validFactor=value=>/^1(?:\.\d{1,3})?$/.test(trim(value))&&Number(value)<=1.1;
 const validOutputQty=(v,unit,cat)=>countUnit(trim(unit))?validCount(v):['PINS','EINS','COAT'].includes(cat)?precision(v):validLength(v);
 const normalize=v=>trim(v).replace(/%%c/ig,'Φ').replace(/%%d/ig,'°').replace(/(\d)[xX](?=\d)/g,'$1×');
 const compact=(...a)=>a.filter(Boolean).join(' ');
 function pipeSpecKey(spec){
  const token=code(normalize(spec)).replace(/\s+/g,'').replace(/[ØΦ]/g,'Φ').replace(/[X*]/g,'×');
  const size=token.match(/^Φ?(\d+(?:\.\d+)?)×(\d+(?:\.\d+)?)$/);
  return size?'Φ'+Number(size[1])+'×'+Number(size[2]):token;
 }
 function lookup(p){
  function idx(rows,fields){
   const map=new Map();
   const key=keys=>keys.map(code).join('\u001f');
   for(const row of rows){
    const k=key(fields.map(f=>row[f]));
    if(map.has(k))throw Error('库内有重复主键：'+fields.map(f=>row[f]).join(' / '));
    map.set(k,row);
   }
   return (...k)=>map.get(key(k));
  }
  const tag=['物料代号',grades];
  const pipeKey=(t,dn)=>code(t)+'\u001f'+code(dn),pipes=new Map(),bySpec=new Map();
  for(const r of p.db.pipes){
   const id=pipeKey(r.表名,r.DN);if(!pipes.has(id))pipes.set(id,[]);
   const options=pipes.get(id);if(options.some(x=>code(x.壁厚)===code(r.壁厚)))throw Error('同一口径存在重复规格：'+r.表名+' / '+r.DN);
   options.push(r);
   const k=pipeKey(r.表名,pipeSpecKey(r.壁厚));
   if(!bySpec.has(k))bySpec.set(k,new Set());
   bySpec.get(k).add(String(r.DN));
  }
  const pipeOptions=(t,dn)=>pipes.get(pipeKey(t,dn))||[];
  const pipeDNs=(t,spec)=>bySpec.get(pipeKey(t,pipeSpecKey(spec)));
  const pipe=(t,dn,spec='')=>{
   const candidates=pipeOptions(t,dn);
   if(trim(spec)){
    const exact=candidates.find(x=>code(normalize(x.壁厚))===code(normalize(spec)));
    if(exact)return exact;
    const options=candidates.filter(x=>pipeSpecKey(x.壁厚)===pipeSpecKey(spec));
    return options.length===1?options[0]:undefined;
   }
   return candidates.length===1?candidates[0]:undefined;
  };
  return {formatting:p.formatting||'legacy',grade:idx(p.db.grades,[grades]),pipe,pipeOptions,pipeDNs,bolt:idx(p.db.bolts,['表名','DN']),
   gasket:idx(p.db.gaskets,['表名','DN']),valve:idx(p.valves,tag),medium:idx(p.media,['物料代号']),condition:idx(p.conditions,tag)};
 }
 function prefersMedia(index,selected,m){return index.formatting==='original'&&!(selected?.阀门名称||selected?.阀门型号)&&!!(m?.阀门名称||m?.阀门型号)}
 function resolve(l,it,index){
  const cat=it.cat, dn=trim(it.dn)||l.dn, grade=code(it.grade)||l.grade;
  const g=index.grade(grade)||{},pipe=index.pipe(g.管子壁厚表,dn,it.spec),exactValve=index.valve(l.media,grade),medium=index.medium(l.media);
  const useMedium=prefersMedia(index,exactValve,medium),v=useMedium?medium:(exactValve||{});
  const pn=trim(it.pn)||(cat==='FFL'?trim(g.PN):'');
  let fields=[];
  if(cat==='AGZ')fields=[g.管子名称,pipe?normalize(pipe.壁厚):g.管子壁厚表==='无'?'DN'+dn:'',g.管子材料,g.管子标准号];
  if(cat==='CWT')fields=[normalize(g.弯头名称),compact('DN'+dn,normalize(g.弯头代号)),g.弯头材料,g.弯头标准号];
  if(cat==='BFM')fields=[v.阀门名称,v.阀门型号?(/DN\s*\d/i.test(v.阀门型号)?v.阀门型号:compact(v.阀门型号,'DN'+dn)):'',v.材料,v.标准号];
  if(cat==='FFL')fields=[g.法兰名称,compact((g.法兰类型||'DN')+dn+(g.法兰系列号||''),pn,g.法兰面),g.法兰材料,g.法兰标准号];
  let [name,spec,material,standard]=['name','spec','material','standard'].map((k,i)=>trim(it[k])||trim(fields[i]));
  if(cat==='AGZ'&&pipe)spec=normalize(pipe.壁厚);
  if(trim(it.spec)&&!/DN\s*\d/i.test(spec)){
   if(cat==='BFM')spec=compact(spec,'DN'+dn);
   if(['CWT','EQT'].includes(cat))spec=compact('DN'+dn,spec);
  }
  if(index.formatting==='original'&&!it.spec){
   if(cat==='BFM'&&v.阀门型号&&!/DN\s*\d/i.test(v.阀门型号))spec=v.阀门型号+',DN'+dn;
   if(cat==='CWT')spec='DN'+dn+','+normalize(g.弯头代号);
   if(cat==='FFL')spec=[(g.法兰类型||'DN')+dn+(g.法兰系列号||''),pn,trim(g.法兰面)].join(',');
  }
  if(index.formatting==='original'&&trim(it.spec)&&!/DN\s*\d/i.test(it.spec)){
   if(cat==='BFM')spec=trim(it.spec)+',DN'+dn;
   if(['CWT','EQT'].includes(cat))spec='DN'+dn+','+normalize(it.spec);
  }
  return {id:it.id,lineId:l.id,tag:l.tag,cat,grade,dn,pn,name,spec,material,standard,unit:trim(it.unit),qty:Number(it.qty),note:trim(it.note),strength:'',weight:trim(it.weight),
   useMedium:cat==='BFM'&&useMedium,ref:cat==='AGZ'&&pipe?g.管子壁厚表+' #'+pipe.记录号:cat==='BFM'&&v.阀门名称?(useMedium?'物料初选 ':'阀门选用 ')+l.media+' / '+grade:g.记录号?'管件定义 #'+g.记录号:'项目录入'};
 }
 function editFormal(p,src,values){
  const id=src.id+':'+src.cat;const store=p.formal??={};const adjusted={...store[id]};
  for(const [k,v] of Object.entries(values)){
   if(k==='qty'){
    if(Number(v)===Number(src.qty))continue;
    if(Number(v)===src.baseQty){delete adjusted.qty;delete adjusted.baseQty}
    else{adjusted.qty=trim(v);adjusted.baseQty=src.baseQty??src.qty}
   }else if(['name','spec','dn','pn','material','standard','note','strength','unit','weight'].includes(k)&&trim(v)!==trim(src[k]))adjusted[k]=trim(v);
  }
  if(Object.keys(adjusted).length)store[id]=adjusted;else delete store[id];
 }
 T.editFormal=editFormal;
 function build(p){
  const index=lookup(p),details=[],issues=[],byLine=new Map(),draft=[],held=[],usable=[],fits=[];
  const original=p.formatting==='original',scale=10000;
  const lineIndex=new Map(p.lines.map(l=>[l.id,l]));
  const warn=(l,it,code,msg,level='error')=>{
   const entry={lineId:l?.id||'',tag:l?.tag||'工程',id:it?.id||'',cat:it?.cat||'',code,msg,level};
   issues.push(entry);return entry;
  };
  const hold=(x,why)=>{x.hold=why;held.push(x)};
  const conflicts=T.duplicateEquipment(p.equipment);
  for(const tag of conflicts)warn({id:'',tag},{id:'',cat:'EINS'},'EQUIPMENT_DUPLICATE',tag+' 设备位号重复，冲突设备未计入，请核对位号与台数');
  const model=p.formal||{},seen=new Set(),fitById=new Map();
  function apply(x){
   x.baseQty=x.qty;
   const id=x.id+':'+x.cat,c=model[id];if(!c)return false;
   seen.add(id);
   if(c.hide)return true;
   for(const key of ['name','spec','dn','pn','material','standard','note','strength','unit','weight']){
    if(typeof c[key]==='string')x[key]=trim(c[key]);
   }
   if(c.qty!==undefined){
    if(!(countUnit(x.unit)?validCount:precision)(c.qty))throw Error('分表调整数量不合法：'+x.tag);
    if(c.baseQty!==undefined&&Number(c.baseQty)!==x.qty)warn(lineIndex.get(x.lineId),x,'FORMAL_STALE',x.name+' 底稿用量已变，分表原调整量 '+c.qty+' 暂停使用，请复核');
    else x.qty=Number(c.qty);
   }
   x.ref+='（正式表调整）';x.modified=true;
   return false;
  }
  function accept(x,l,it,reasons=[]){
   if(!trim(x.name))reasons.push('名称未填');
   if(!trim(x.unit))reasons.push('单位未填');
   if(!Number.isFinite(x.qty)||x.qty<0||(countUnit(x.unit)&&!Number.isInteger(x.qty)))reasons.push('数量无效');
   if(x.lineId&&!trim(x.spec))reasons.push('规格未填');
   if(x.weight&&!validLength(x.weight)){warn(l,it,'WEIGHT','单重无效，未计算总重');x.weight=''}
   if(reasons.length)hold(x,[...new Set(reasons)].join('。'));
   else if(x.qty>0)usable.push(x);
   details.push(x);
  }

  for(const l of p.lines){
   const grade=index.grade(l.grade);
   if(!grade)warn(l,null,'GRADE','未定义管道等级 '+l.grade+'，请按项目等级表补录，不能用相近代号代替');
   if(l.grade==='L1E'&&grade?.PN==='PN10')warn(l,null,'LIB_VERSION','L1E 在历史截图为 PN16，本库为 PN10，请核对项目等级。','review');
   if(!trim(l.start)||!trim(l.end))warn(l,null,'ENDS','起点或终点尚未填写','review');
   if(!l.items.length)warn(l,null,'EMPTY','没有材料行');
   const start=usable.length;
   for(const it of l.items){
    const x=resolve(l,it,index),g=index.grade(x.grade);
    const check=(c,m,level)=>warn(l,it,c,m,level);
    const pending=[];
    const reject=(code,msg)=>{pending.push(msg);check(code,msg)};
    const state={id:it.id,lineId:l.id,tag:l.tag,cat:it.cat,raw:trim(it.qty),status:'ok',source:it.sourceRow||'',reason:''};
    draft.push(state);
    const continuous=it.cat==='AGZ'||(['DGJ','EQT'].includes(it.cat)&&['m','m²','m³','kg','t'].includes(it.unit));
    if(!state.raw){state.status='blank';state.reason=T.categories[it.cat]+'尚未填数量，确认没有时填 0';check('MISSING_QTY',state.reason);continue}
    if(!(continuous?validLength:validCount)(it.qty)){
     state.status='held';state.reason=continuous?'数量需非负，最多 7 位整数和 3 位小数':'件数需为非负整数，最多 7 位';
     check('QUANTITY',state.reason);hold({...x,qty:it.qty},state.reason);continue;
    }
    if(x.qty===0){
     state.status='zero';
     if(it.cat==='FFL'&&trim(it.joints)&&Number(it.joints)!==0)check('JOINT_ZERO','法兰数量为 0，但仍填有连接副数，请核对');
     continue;
    }
    const prior={...x},isRemoved=apply(x);
    const modifiedFit=it.cat==='FFL'&&(isRemoved||['qty','name','spec','material','standard','dn','pn'].some(k=>prior[k]!==x[k]));
    if(modifiedFit)check('FORMAL_FIT','法兰正式表有调整，请核对数量、等级、连接副数及由此生成的配套件','review');
    if(isRemoved||!x.qty){
     state.status='removed';state.reason='正式表删除或调零，未计入';
     check('FORMAL_REMOVED',state.reason+'。可撤销或清除正式表调整。','review');continue;
    }
    if(!/^[1-9]\d{0,4}$/.test(x.dn))reject('DN','公称直径需为正整数');
    if(!g)reject('ITEM_GRADE','材料行等级 '+x.grade+' 未定义');
    if(!x.name)reject('NAME',it.cat==='BFM'?'未选阀门，请填写名称或维护物料和等级对应的阀门':'材料名称未填');
    if(x.cat==='AGZ'&&!x.spec&&index.pipeOptions(g?.管子壁厚表,x.dn).length>1)
     reject('PIPE_CHOICE','DN'+x.dn+' 有多条壁厚记录，打开材料与配套选择规格');
    if(!x.spec)reject('SPEC',it.cat==='AGZ'?'DN'+x.dn+' 未匹配壁厚，请选择规格或维护壁厚表':'缺少技术规格或型号');
    if(!x.unit)reject('UNIT','缺少单位');
    const namedDN=x.spec.match(/DN\s*(\d+)/i);
    if(namedDN&&['AGZ','BFM','CWT','FFL'].includes(x.cat)&&Number(namedDN[1])!==Number(x.dn))reject('SPEC_DN','手填规格中的 DN 与该行公称直径不同');
    if(x.cat==='AGZ'&&x.spec&&g&&(trim(it.spec)||x.modified)){
     const known=index.pipeDNs(g.管子壁厚表,x.spec);
     if(known&&!known.has(x.dn))reject('PIPE_SPEC_DN',x.spec+' 在本管表对应 DN'+[...known].join('、DN')+'，与本行 DN'+x.dn+' 不符');
     else if(!known&&g.管子壁厚表!=='无')check('PIPE_MANUAL','本管表未见手填规格 '+x.spec+'，请核实项目数据','review');
    }
    if(x.cat==='BFM'&&x.useMedium&&!it.name)check('VALVE_FALLBACK','未见此组合的专用阀门，按物料初选带入，待核实','review');
    if(!x.material)check('MAT','缺少材料，请查项目选用表','review');
    if(!x.standard)check('STANDARD','未填写标准号','review');
    if(x.cat==='CWT'&&!g?.弯头代号&&!trim(it.spec)){
     if(!/\d+(?:°|度)/.test(x.name)&&/^DN\s*\d+[,，]?\s*$/i.test(x.spec))reject('ELBOW','弯头只有口径，请补充角度或技术规格');
     else check('ELBOW','请核对弯头角度及系列','review');
    }
    if(x.cat==='AGZ'&&x.modified&&prior.dn!==x.dn&&prior.spec===x.spec)reject('PIPE_DN','分表已改公称直径但未改管规格，请确认');
    if(x.cat==='FFL'){
     const flangeDN=x.spec.match(/^\s*(?:PL|SO|WN|SW|TH|BL)\s*(\d{1,5})(?=\D|$)/i);
     const flangePN=x.spec.match(/(?:^|[,，;；/\s－–—-])PN\s*([0-9]+(?:\.[0-9]+)?)(?=[,，;；/\s－–—-]|$)/i);
     const gradePN=x.pn.match(/^PN\s*([0-9]+(?:\.[0-9]+)?)$/i);
     if(flangeDN&&+flangeDN[1]!==+x.dn)reject('SPEC_DN','法兰规格口径与本行 DN 不符，暂停配套');
     if(flangePN&&gradePN&&+flangePN[1]!==+gradePN[1])reject('SPEC_PN','法兰规格中的 PN 与本行压力等级不同，暂停配套');
    }
    if(x.cat==='FFL'&&g&&code(x.pn)!==code(g.PN))reject('FLANGE_OVERRIDE','法兰 PN 与当前行等级不符，暂停计入及带出配套件');
    accept(x,l,it,pending);
    if(x.hold){state.status='held';state.reason=x.hold;continue}
    if(it.cat!=='FFL')continue;
    const auto=p.takeoff==='observed'&&!trim(it.joints);
    const basis=auto?String(x.qty):trim(it.joints);
    const n=Number(basis),use=auto?'法兰栏':'手填副数';
    const fit={lineId:l.id,tag:l.tag,id:it.id,grade:x.grade,dn:x.dn,pn:x.pn,qty:x.qty,basis:basis&&validCount(basis)?n:null,auto,
     gasket:0,bolt:0,nut:0,table:trim(g.螺栓螺母表),record:'',state:'待核',note:'',rateB:0,rateN:0};
    fits.push(fit);fitById.set(x.id,fit);
    function problem(c,m){fit.state='异常';fit.note+=(fit.note?'。':'')+m;check(c,m)}
    if(!basis){problem('JOINTS','法兰连接副数未填，未计配套件。无配套时填 0');continue}
    if(!validCount(basis)){problem('JOINTS','连接副数需为非负整数');continue}
    if(!n){fit.state='明确不配';fit.note='副数手填 0';check('NO_FIT','已手填 0，未带出法兰配套件','review');continue}
    const custom=it.fitChecked&&(it.checkedKey==null||it.checkedKey===T.fitKey(l,it,g));
    const different=['name','spec','material','standard'].some(k=>trim(it[k])&&T.code(it[k])!==T.code(resolve(l,{...it,name:'',spec:'',material:'',standard:''},index)[k]));
    if((different&&!custom)||['name','spec','dn','pn','standard','material'].some(k=>prior[k]!==x[k])){
     problem('FLANGE_OVERRIDE','法兰有手工调整，请在底稿核实等级及配套条件');continue;
    }
    if(n>x.qty)check('MANY_JOINTS','连接副数大于法兰数量，请复核','review');
    fit.state='吻合';
    if(auto){
     fit.note='暂按法兰栏数量配套；单片与成副口径须由项目确认';
     check('FIT_ASSUMPTION',fit.note,'review');
    }
    const gen=(cat,name,spec,material,standard,unit,qty,strength,ref)=>{
     const item={...x,cat,name:trim(name),spec:trim(spec),material:trim(material),standard:trim(standard),unit,qty,strength:trim(strength),weight:'',ref,auto:true,modified:false};
     const removed=apply(item);
     if(removed||item.qty!==qty)problem('FASTENER_LOSS',T.categories[cat]+' 应为 '+qty+'，分表调整后为 '+(removed?'已删除':item.qty));
     if(removed)return;
     if(!item.name||!item.spec)problem('FIT_SPEC','配套件名称或规格缺失，未进入汇总');
     accept(item,l,it);
    };
    const qtyInfo=use+' '+n;
    if(g.垫片名称&&g.垫片名称!=='无'){
     const gs=index.gasket(g.垫片名称,x.dn);
     const thick=trim(it.gasket)||trim(gs?.厚度);
     const good=thick&&validLength(thick)&&Number(thick)>0;
     if(thick&&!good)problem('GASKET_VALUE','垫片厚度无效，未采用错误值');
     const spec=original?[x.pn,'DN'+x.dn,...(good?['厚度='+thick]:[]),trim(g.法兰面)].join(','):compact('DN'+x.dn,x.pn,g.法兰面,good?'δ'+thick:'');
     fit.gasket=n;
     gen('GSK',g.垫片名称,spec,g.垫片材料,g.垫片标准号,original?'个':'片',n,'','管件定义 #'+(g.记录号||'项目')+' · '+qtyInfo);
     if(!thick&&fit.table!=='无')check('GASKET','垫片厚度未提供，已列数量，规格需要复核','review');
     if(!g.垫片材料||!g.垫片标准号)check('GASKET_INFO','密封件材质或标准缺失','review');
    }else if(!g.垫片名称)problem('GASKET_NAME','未定义垫片，请核对是否需要。无需时将名称设为“无”');
    if(fit.table==='无')continue;
    const b=index.bolt(fit.table,x.dn);
    if(!b){problem('FASTENER','紧固件未匹配：'+(fit.table||'未填表名')+' / DN'+x.dn+(x.grade==='L1G'?'，修订库原引用可能缺右括号':''));continue}
    if(!['螺栓数量','螺母数量'].every(k=>validCount(b[k])&&Number(b[k])>0)){problem('BOLT_AMOUNT','紧固件表定数量无效，未生成');continue}
    if(!b.螺栓材料||!b.螺母材料)check('FASTENER_MATERIAL','库中材质空白，等级另列，不能用等级代替材质','review');
    fit.record=String(b.记录号||'项目');fit.rateB=Number(b.螺栓数量);fit.rateN=Number(b.螺母数量);
    fit.bolt=n*fit.rateB;fit.nut=n*fit.rateN;
    const ref=fit.table+' #'+fit.record+' · '+qtyInfo;
    gen('BLT',b.螺栓名称,b.螺栓规格,b.螺栓材料,b.螺栓标准,original?'个':'根',fit.bolt,b.螺栓等级,ref);
    gen('NUT',b.螺母名称,b.螺母规格,b.螺母材料,b.螺母标准,'个',fit.nut,b.螺母等级,ref);
   }
   byLine.set(l.id,{issues:[],count:usable.length-start});
  }
  for(const it of p.extra){
   const l={tag:trim(it.tag)||'附表',id:''};
   if(it.cat==='EINS'&&it.source&&conflicts.has(code(it.tag))){hold({...it},'设备位号重复，请更正并刷新');continue}
   if(!precision(it.qty)){warn(l,it,'EXTRA_QTY','附表数量未填或不合法');hold({...it},'附表数量未填或不合法');continue}
   if(!Number(it.qty))continue;
   if(!trim(it.name)||!trim(it.unit))warn(l,it,'EXTRA','附表名称或单位未填');
   if(countUnit(it.unit)&&!validCount(it.qty))warn(l,it,'EXTRA_COUNT','附表计件数量必须为整数');
   const generated={id:it.id,lineId:'',tag:l.tag,cat:it.cat,qty:Number(it.qty),ref:it.source?'附表计算 '+it.tag:'项目附表',auto:false,source:it.source||'',cold:it.cat==='PINS'&&T.code(it.ins)[0]==='C',
    ...Object.fromEntries(['grade','dn','pn','name','spec','material','standard','unit','note','strength','weight'].map(k=>[k,trim(it[k])]))};
   if(!apply(generated))accept(generated,l,it);
  }
  for(const m of p.manual||[]){
   const l=lineIndex.get(m.lineId);
   if(m.lineId&&!l){warn(null,m,'ORPHAN','手工材料的来源管段已不存在，未计入');continue}
   const rec={...m,qty:Number(m.qty),ref:'手动插入',tag:l?.tag||m.tag||'总表补项'};
   const reasons=[];
   if(!precision(m.qty)||!m.name||!m.unit||l&&!m.spec||countUnit(m.unit)&&!validCount(m.qty)){
    reasons.push('手工材料缺字段或数量无效');warn(l,m,'MANUAL',reasons[0]);
   }
   if(m.cat==='FFL')warn(l,m,'MANUAL_FLANGE','手工插入的正式表法兰不自动生成配套，请核实','review');
   if(l&&!reasons.length&&rec.qty)byLine.get(l.id).count++;
   accept(rec,l,m,reasons);
  }
  for(const key of Object.keys(model))if(!seen.has(key)&&!model[key].hide)warn(null,null,'ORPHAN_ADJUST','原分表调整没有对应的有效底稿行，已停用','review');
  for(const [k,miss] of Object.entries(p.specTrace||{}))for(const message of miss)warn(null,{cat:k,id:''},'AUX_MISSING',String(message));
  const pipesByLine=new Map();
  for(const x of usable)if(x.lineId&&x.cat==='AGZ') {
   if(!pipesByLine.has(x.lineId))pipesByLine.set(x.lineId,[]);
   pipesByLine.get(x.lineId).push(x);
  }
  const allFeatures=p.lines.map(l=>{
   const m=index.medium(l.media)||{},v=index.condition(l.media,l.grade)||{};
   const pipeList=pipesByLine.get(l.id)||[], candidates=[...new Set(pipeList.filter(x=>x.dn===l.dn&&x.grade===l.grade).map(x=>x.spec))];
   const fallback=index.pipe(index.grade(l.grade)?.管子壁厚表,l.dn);
   const result={id:l.id,tag:l.tag,media:l.media,dn:l.dn,grade:l.grade,ins:l.ins,start:l.start,end:l.end,note:l.note,
     管道规格:candidates.length===1?candidates[0]:candidates.length>1?'':normalize(fallback?.壁厚)};
   for(const k of ['介质名称','介质状态','工作压力','工作温度','设计压力','设计温度','压力管道代号','试验介质','试验压力','清洗介质','隔热材料','隔热厚度','内外防护','焊缝检测','泄漏试验','流程尾号','备注'])result[k]=trim(v[k])||trim(m[k]);
   result.备注=result.备注||l.note;
   for(const k of Object.keys(result))if(typeof p.features?.[l.id]?.[k]==='string'&&!['id','tag','media','grade','dn'].includes(k))result[k]=p.features[l.id][k];
   if(candidates.length>1&&!result.管道规格)warn(l,null,'FEATURE_PIPE','同管号有多种主管规格，请在特性表确认','review');
   return result;
  });
  const context={index,allFeatures,usable};
  const stale=[];
  for(const [cat,base] of Object.entries(p.auxSources||{})){
   if(!T.auxMatches(p,cat,base,context)){
    stale.push(cat);
    warn(null,{cat,id:''},'AUX_STALE',T.categories[cat]+'来源已改变，旧计算行已暂停汇总，请刷新并复核。');
   }
  }
  for(let i=usable.length-1;i>=0;i--){
   const v=usable[i];
   if(v.source&&stale.includes(v.cat)){hold(v,'附表来源改变，需刷新计算');usable.splice(i,1)}
  }
  const groups=new Map(),keys=['cat','grade','dn','pn','name','spec','material','strength','standard','unit','note','weight'];
  const groupKey=d=>(d.cold?'C:':'')+(p.grouping==='visible'?JSON.stringify(['view',d.cat,d.name,d.spec,d.material||d.strength||'',d.unit,compact(d.standard,d.note)]):JSON.stringify(keys.map(f=>d[f]||'')));
  for(const d of usable){
   const k=groupKey(d);
   if(!groups.has(k))groups.set(k,{...Object.fromEntries(keys.map(f=>[f,d[f]||''])),sources:[],scaled:0,cold:!!d.cold});
   const row=groups.get(k);
   row.scaled+=Math.round(d.qty*scale);
   if(!Number.isSafeInteger(row.scaled))throw Error('汇总数量超出精度，请拆分工程');
   row.sources.push({lineId:d.lineId,id:d.id,cat:d.cat,tag:d.tag,qty:d.qty,ref:d.ref,grade:d.grade||'',dn:d.dn||'',pn:d.pn||'',auto:!!d.auto,weight:d.weight||''});
  }
  const positions=Object.keys(T.categories),overrides=new Set(),sourceTotals=new Map();
  const edits=Object.keys(p.factorDraft||{});
  if(edits.length)warn(null,null,'FACTOR_PENDING',edits.length+' 项系数尚未应用，仍按上次系数汇总。请在总材料表打系数中应用或放弃草稿。');
  const totals=Array.from(groups.entries()).map(([key,{scaled,...r}])=>{
   const combo=JSON.stringify([r.name,r.material]);
   const fac=trim(p.factors[combo])||trim(p.factors[r.cat])||'1';
   if(!validFactor(fac))throw Error('系数应在 1.000 至 1.100 之间');
   const permille=BigInt(Math.round(Number(fac)*1000)),product=BigInt(scaled)*permille;
   const disc=countUnit(r.unit),places=['COAT','PINS','EINS'].includes(r.cat)&&p.version>=2?10000:1000;
   const scaleProduct=BigInt(scale)*1000n;
   const adjusted=disc?Number((product+scaleProduct-1n)/scaleProduct):Number((product*BigInt(places)+scaleProduct/2n)/scaleProduct)/places;
   const override=p.adjust?.[key],result={...r,qty:scaled/scale,factor:Number(fac),factorKey:combo,adjusted,key};
   if(p.grouping==='visible')for(const col of ['dn','pn','grade','weight']){
    const options=[...new Set(r.sources.map(q=>q[col]))];
    if(options.length>1){result[col]=col==='weight'?'':options.filter(Boolean).join('/');result.mixed=true;}
   }
   if(result.mixed)warn(null,r,'MIXED_KEY',r.name+' 按样本字段合并了不同等级、口径或单重，请在来源中核对','review');
   if(override){
    overrides.add(key);
    for(const field of keys.filter(k=>k!=='cat'))if(typeof override[field]==='string')result[field]=override[field];
    if(override.adjusted!==undefined){
     if(!precision(override.adjusted))throw Error('总表调整数量无效');
     if(override.base===result.qty&&override.factor===result.factor)result.adjusted=Number(override.adjusted);
     else warn(null,null,'STALE_TOTAL',result.name+' 的基础用量或系数已变化，原手填用量已停用，请复核');
    }
    result.changed=true;
    if(!trim(result.name)||!trim(result.unit)||countUnit(result.unit)&&!Number.isInteger(result.adjusted)){
     warn(null,r,'BAD_TOTAL','已忽略缺少名称、单位或件数非法的总表调整');Object.assign(result,r,{adjusted,changed:false});
    }
   }
   if(result.cat==='FFL'&&result.changed&&result.qty!==result.adjusted){
    warn(null,r,'FLANGE_TOTAL',result.name+' 的总表数量已经手调，未更改底稿配套数量，请重新核实');
   }
   if(['GSK','BLT','NUT'].includes(result.cat)&&result.adjusted<result.qty){
    warn(null,r,'FASTENER_TOTAL',result.name+' 计入量 '+result.adjusted+' 少于配套原量 '+result.qty+'，请核实总表调整');
    for(const src of result.sources){
     const fit=fitById.get(src.id);if(fit){fit.state='异常';fit.note+='。总表人工减量'}
    }
   }
   for(const s of result.sources)sourceTotals.set(s.id+':'+s.cat,result);
   return result;
  }).sort((a,b)=>positions.indexOf(a.cat)-positions.indexOf(b.cat)||a.name.localeCompare(b.name,'zh-CN')||Number(a.dn)-Number(b.dn)||a.grade.localeCompare(b.grade));
  for(const key of Object.keys(p.adjust||{}))if(!overrides.has(key))warn(null,null,'ORPHAN_TOTAL','有总表调整已不对应当前组合，原值未套用','review');
  const disabled=new Set(p.disabledTags||[]);
  const features=disabled.size?allFeatures.filter(l=>!disabled.has(l.id)):allFeatures;
  const result={details,issues,byLine,index,totals,features,allFeatures,usable,held,draft,fits,sourceTotals,stale};
  if(T.compareLegacy&&p.legacy)T.compareLegacy(p,result,warn);
  for(const x of issues)byLine.get(x.lineId)?.issues.push(x);
  return result;
 }
 Object.assign(T,{build,resolve,lookup,validCount,validLength,validOutputQty,validFactor,normalize});
})(MTO);

(function(T){
 const fields={
  grades:['管道等级','弯头名称','弯头材料','弯头标准号','管子名称','管子材料','管子标准号','管子壁厚表','法兰名称','PN','法兰材料','法兰标准号','垫片名称','垫片材料','垫片标准号','螺栓螺母表','法兰面','弯头代号','法兰类型','法兰系列号'],
  pipes:['表名','DN','壁厚'],
  bolts:['表名','DN','螺栓名称','螺栓规格','螺栓数量','螺栓材料','螺栓等级','螺栓标准','螺母名称','螺母规格','螺母数量','螺母材料','螺母等级','螺母标准'],
  gaskets:['表名','DN','厚度'],
  media:['物料代号','介质名称','介质状态','工作温度','阀门名称','阀门型号','密封面代号','压力管道代号','工作压力','备注'],
  valves:['物料代号','管道等级','阀门名称','阀门型号','材料','标准号'],
  conditions:['物料代号','管道等级','压力管道代号','介质名称','介质状态','设计压力','设计温度','工作压力','工作温度','试验介质','试验压力','清洗介质','备注']
 };
 const labels={grades:'管件定义',pipes:'管子壁厚',bolts:'紧固件',gaskets:'垫片厚度',media:'物料名称',valves:'阀门选用',conditions:'压力等级'};
 const rows=(p,k)=>['media','valves','conditions'].includes(k)?p[k]:p.db[k];
 const keyNames=k=>fields[k].slice(0,k==='grades'||k==='media'?1:k==='pipes'?3:2);
 const keyFor=(k,r)=>keyNames(k).map(x=>T.code(r[x])).join('\u001f');
 function mergeTable(p,k,imports){
  const data=rows(p,k),keys=new Map(data.map((r,i)=>[keyFor(k,r),i])),seen=new Set();
  const updates=[];let count=0;
  for(const r of imports){
   const record=Object.fromEntries(fields[k].map(f=>[f,T.trim(r[f])]));
   const key=keyFor(k,record);
   if(!keyNames(k).every(f=>record[f]))throw Error('主键未填：'+keyNames(k).join('、'));
   if(seen.has(key))throw Error('导入表包含重复的记录：'+keyNames(k).map(f=>record[f]).join(' '));
   if('DN' in record&&!/^[1-9]\d{0,4}$/.test(record.DN))throw Error('DN 应填写正整数');
   if(k==='bolts'&&['螺栓数量','螺母数量'].some(f=>!T.validCount(record[f])||!Number(record[f])))throw Error('每副数量需为正整数');
   seen.add(key);
   const idx=keys.get(key);
   if(idx!==undefined)count++;
   updates.push([idx,{...record,记录号:'项目'}]);
  }
  for(const [i,r] of updates)if(i===undefined)data.push(r);else data[i]=r;
  return {added:updates.length-count,updated:count};
 }
 function projectText(p){
  const text=JSON.stringify(p);
  if(text.length>25000000||(text.length>20000000&&new TextEncoder().encode(text).byteLength>60000000))
   throw Error('工程超过 2500 万字符或 60 MB，请分项目备份及保存');
  return text;
 }
 T.projectText=projectText;
 function restore(txt){
  if(typeof txt!=='string'||txt.length>60000000)throw Error('工程文件过大或类型不正确');
  const p=JSON.parse(txt.replace(/^\uFEFF/,''),(key,value)=>{
   if(['__proto__','prototype','constructor'].includes(key))throw Error('文件存在无效字段');
   if(typeof value==='string'&&value.length>8192)throw Error('工程字段过长');
   return value;
  });
  if(txt.length>20000000)projectText(p);
  const must=(flag,msg='工程文件格式不正确')=>{if(!flag)throw Error(msg)};
  must(p&&p.format==='tongcai-project'&&[1,2].includes(p.version),'仅支持统材助手的 .tcproj 或工程 JSON');
  must(p.takeoff==null||['observed','explicit'].includes(p.takeoff),'配套计算方式无效');
  must(p.grouping==null||['strict','visible'].includes(p.grouping),'汇总方式无效');
  const ids=new Set();
  function record(r){
   must(r&&typeof r==='object'&&/^[0-9a-f]{24}$/.test(r.id));
   must(!ids.has(r.id),'记录标识重复');ids.add(r.id);
  }
  record(p);must(typeof p.name==='string'&&p.name.trim().length>0);
  must(p.db&&p.factors&&Array.isArray(p.lines)&&Array.isArray(p.extra)&&p.lines.length<=30000);
  must(Array.isArray(p.order)&&p.order.length===5&&T.order.every(k=>p.order.includes(k)));
  for(const k of Object.keys(fields)){
   const arr=rows(p,k);must(Array.isArray(arr));
   for(const r of arr){
    must(keyNames(k).every(f=>typeof r[f]==='string'&&r[f].trim()));
    must(Object.values(r).every(x=>typeof x==='string'||typeof x==='number'));
   }
  }
  const flat=row=>!!row&&typeof row==='object'&&!Array.isArray(row)&&Object.values(row).every(v=>typeof v==='string'||typeof v==='number'||typeof v==='boolean'||v===null);
  must(flat(p.factors)&&['no','designer','revision'].every(k=>typeof p[k]==='string'),'工程信息缺少必要字段');
  for(const key of ['formal','features','adjust'])if(p[key]!==undefined)must(p[key]&&typeof p[key]==='object'&&!Array.isArray(p[key])&&Object.values(p[key]).every(flat),'调整表结构不正确');
  if(p.factorDraft!==undefined)must(flat(p.factorDraft)&&Object.values(p.factorDraft).every(s=>typeof s==='string'),'待应用系数格式有误');
  if(p.manual!==undefined){
   must(Array.isArray(p.manual)&&p.manual.every(row=>flat(row)&&Object.hasOwn(T.categories,row.cat)));
   for(const row of p.manual)record(row);
  }
  if(p.equipment!==undefined)must(Array.isArray(p.equipment)&&p.equipment.every(flat));
  if(p.disabledTags!==undefined)must(Array.isArray(p.disabledTags)&&p.disabledTags.every(x=>typeof x==='string'));
  if(p.specTrace!==undefined)must(p.specTrace&&Object.values(p.specTrace).every(lines=>Array.isArray(lines)&&lines.every(s=>typeof s==='string')));
  if(p.catalog!==undefined)must(p.catalog&&Object.values(p.catalog).every(v=>Array.isArray(v)&&v.every(t=>typeof t==='string')));
  if(p.db.tracing!==undefined)must(Array.isArray(p.db.tracing)&&p.db.tracing.every(t=>flat(t)&&/^[1-9]\d{0,4}$/.test(t.DN1)&&/^[1-9]\d{0,4}$/.test(t.DN2)),'伴热对应表无效');
  if(p.thermal!==undefined)must(flat(p.thermal));
  if(p.paint!==undefined){
   must(p.paint&&typeof p.paint==='object'&&!Array.isArray(p.paint));
   const {lines,...rest}=p.paint;must(flat(rest)&&(lines===undefined||Array.isArray(lines)&&lines.every(i=>typeof i==='string')));
  }
  if(p.auxAudit!==undefined)must(p.auxAudit&&typeof p.auxAudit==='object'&&Object.values(p.auxAudit).every(a=>Array.isArray(a)&&a.every(flat)));
  if(p.legacy!==undefined){
   const L=p.legacy;
   must(L&&L.version===1&&['formal','draft','final','tags','listing'].includes(L.stage)&&typeof L.title==='string'&&L.stages&&typeof L.stages==='object'&&L.profiles&&typeof L.profiles==='object','原表对照索引无效');
   for(const [k,v]of Object.entries(L.stages))must(['formal','draft','final'].includes(k)&&Array.isArray(v)&&v.every(q=>flat(q)&&typeof q.tag==='string'&&Object.hasOwn(T.categories,q.cat)));
   must([L.oldTotal,L.features].every(a=>Array.isArray(a)&&a.every(flat))&&Object.values(L.profiles).every(flat)&&Array.isArray(L.warnings)&&L.warnings.every(x=>typeof x==='string'));
  }
  const tags=new Set();
  for(const l of p.lines){
   record(l);must(T.order.every(k=>typeof l[k]==='string')&&typeof l.tag==='string'&&Array.isArray(l.items));
   must(/^[1-9]\d{0,4}$/.test(l.dn)&&l.grade&&l.media&&l.seq,'管号字段不完整');
   const key=T.identity(l); must(!tags.has(key),'管号重复');tags.add(key);
   const fromTag=T.parts(l.tag,p.order);must(!fromTag.error&&T.identity(fromTag)===key,'管号与拆分字段不一致');
   for(const it of l.items){record(it);must(flat(it));must(['AGZ','BFM','CWT','FFL','DGJ','EQT','GSK','BLT','NUT'].includes(it.cat));}
  }
  for(const x of p.extra){record(x);must(flat(x));must(['EINS','PINS','COAT'].includes(x.cat))}
  T.build(p);return p;
 }
 function demo(lib){
  const p=T.project('公用工程示例',lib);p.sample=true;p.no='DEMO-01';p.designer='示例';
  const data=[['CW-1001-200-L1B','水箱','泵 A','12.5',3,2,1],['CW-1002-200-L1B','泵 A','分配器','8.2',2,4,2],
    ['PW-2001-250-M2B','泵 B','接口 03','21',2,2,1],['PW-2002-300-M4B','接口 03','接口 04','6.5',4,0,0],['WS-3001-200-N2B','设备 01','设备 02','4.8',1,2,1]];
  p.media=[{物料代号:'CW',介质名称:'循环水'},{物料代号:'PW',介质名称:'工艺水'},{物料代号:'WS',介质名称:'示例介质'}];
  p.valves=[{物料代号:'CW',管道等级:'L1B',阀门名称:'闸阀',阀门型号:'示例-A',材料:'示例材质',标准号:'演示'},
   {物料代号:'PW',管道等级:'M2B',阀门名称:'球阀',阀门型号:'示例-B',材料:'示例材质',标准号:'演示'},
   {物料代号:'PW',管道等级:'M4B',阀门名称:'球阀',阀门型号:'示例-C',材料:'示例材质',标准号:'演示'},
   {物料代号:'WS',管道等级:'N2B',阀门名称:'截止阀',阀门型号:'示例-D',材料:'示例材质',标准号:'演示'}];
  for(const [tag,start,end,len,elbows,flanges,joints] of data){
   const [l]=T.insert(p,T.preview(p,tag));l.start=start;l.end=end;
   [len,0,elbows,flanges].forEach((n,i)=>l.items[i].qty=String(n));
   l.items[3].joints=String(joints);
  }
  p.lines[0].items[1].qty='1';
  p.lines[2].items[1].qty='2';
  T.initLibrary(p,'conditions');
  return p;
 }
 function dxfTags(text){
  if(text.startsWith('AutoCAD Binary')||text.startsWith('AC10'))throw Error('请选择 ASCII 文本 DXF，DWG 需先在 CAD 内导出管号或另存为 DXF');
  const rows=text.replace(/^\uFEFF/,'').split(/\r\n?|\n/),result=[];
  let section='',type='',content='';
  function flush(){
   if(section==='ENTITIES'&&['TEXT','ATTRIB','MTEXT'].includes(type)){
    const v=content.replace(/\\U\+([0-9A-F]{4})/ig,(_,x)=>String.fromCharCode(parseInt(x,16))).replace(/\\[fFHCWQA][^;]*;/g,'').replace(/[{}]/g,'');
    for(const t of v.split(/\\P|\n/))if(t.split(/[-－–—−‑]/).length>=4)result.push(t.trim());
   }
   content='';
  }
  for(let i=0;i+1<rows.length;i+=2){
   const c=rows[i].trim(),v=rows[i+1].trim();
   if(c==='0'){flush();type=v;if(v==='ENDSEC')section='';}
   else if(c==='2'&&type==='SECTION')section=v;
   else if((c==='1'||c==='3')&&['TEXT','ATTRIB','MTEXT'].includes(type))content+=v;
  }
  flush();return result;
 }
 Object.assign(T,{fields,labels,rows,keyNames,keyFor,mergeTable,restore,demo,dxfTags});
})(MTO);

(function(T){
 const map={名称:'name',技术规格:'spec',公称直径:'dn',管道等级:'grade',材料:'material',备注:'note',PN:'pn',标准号:'standard',物料名称:'media',物料代号:'media',排序号:'cat',单位:'unit',管段编号:'tag'};
 const allowed=['name','spec','dn','grade','material','note','pn','standard','unit'];
 function pasteItem(src,line,dest){
  return {...T.copy(src),id:T.uid(),qty:dest.qty,dn:dest.dn||line.dn,grade:dest.grade||'',joints:'',fitChecked:false};
 }
 function rule(expr){
  const s=T.trim(expr).replace(/[“”]/g,'"').replace(/\.(AND|OR)\./gi,' $1 ');
  const head=s.match(/^REPLACE\s+ALL\s+(\S+)\s+WITH\s+["']([^"']*)["']\s+FOR\s+(.+)$/i);
  if(!head||!allowed.includes(map[head[1]]))throw Error('仅支持示例中的 REPLACE ALL 字段 WITH "值" FOR 条件');
  const parts=[];let text=head[3].trim();
  while(text){
   if(parts.length>=80)throw Error('条件过长，请拆分处理');
   const m=text.match(/^(?:(AND|OR)\b|([()])|(?:ALLTRIM\s*\(\s*([A-Z一-龥]+)\s*\)|([A-Z一-龥]+))\s*==?\s*["']([^"']*)["'])/i);
   if(!m)throw Error('无法识别条件：'+text.slice(0,24));
   if(m[1]||m[2])parts.push((m[1]||m[2]).toUpperCase());
   else{const k=map[m[3]||m[4]];if(!k)throw Error('不支持此条件字段');parts.push(x=>T.trim(x[k])===m[5])}
   text=text.slice(m[0].length).trim();
  }
  let i=0;
  function term(){
   const a=parts[i++];if(a==='('){const inside=or();if(parts[i++]!==')')throw Error('条件括号不配对');return inside}
   if(typeof a!=='function')throw Error('条件不完整');return a;
  }
  function and(){let a=term();while(parts[i]==='AND'){i++;const left=a,right=term();a=x=>left(x)&&right(x)}return a}
  function or(){let a=and();while(parts[i]==='OR'){i++;const left=a,right=and();a=x=>left(x)||right(x)}return a}
  const match=or();if(i!==parts.length)throw Error('请核对条件分组');
  return {match,key:map[head[1]],value:head[2]};
 }
 function replaceItems(p,op,commit=false){
  const idx=T.lookup(p);let count=0;
  for(const l of p.lines)for(const it of l.items){
   const x={...T.resolve(l,it,idx),media:l.media};
   if(op.match&&!op.match(x))continue;
   const changes={};
   if(op.key)changes[op.key]=op.value;
   else{
    if(!op.from)throw Error('请先填写被替换字符');
    for(const k of ['name','spec','material','standard','note'])if(x[k]?.includes(op.from))changes[k]=x[k].split(op.from).join(op.to);
   }
   if(Object.keys(changes).some(k=>changes[k]!==x[k])){
    if(changes.dn!==undefined&&!/^[1-9]\d{0,4}$/.test(changes.dn))throw Error('新公称直径无效');
    count++;if(commit)Object.assign(it,changes,{fitChecked:false});
   }
  }
  return count;
 }
 function initLibrary(p,k){
  const rows=T.rows(p,k),have=new Set(rows.map(r=>T.keyFor(k,r)));let count=0;
  const idx=T.lookup(p);
  for(const l of p.lines){
   const m=idx.medium(l.media)||{};
   const row=Object.fromEntries(T.fields[k].map(f=>[f,k==='conditions'||k==='valves'?m[f]||'':'']));
   if(k!=='grades')row.物料代号=l.media;
   if(k!=='media')row.管道等级=l.grade;
   const key=T.keyFor(k,row);if(have.has(key))continue;
   row.记录号='项目';rows.push(row);have.add(key);count++;
  }
  return count;
 }
 Object.assign(T,{rule,replaceItems,pasteItem,initLibrary});
})(MTO);

(function(T){
 // Use one set of geometry inputs for calculation and invalidation, independent of table visibility.
 function pipeInputs(p,cat,r){
  const coating=cat==='COAT',co=p.paint||{},selected=new Set(co.lines||[]);
  const features=new Map(r.allFeatures.map(f=>[f.id,f])),active=new Map(),known=new Set(),input=[];
  for(const x of r.usable)if(x.cat==='AGZ'&&x.lineId)active.set(x.id,x);
  const add=(l,item,x,raw)=>{
   if(coating&&!co.allPaint&&!selected.has(l.id))return;
   const feat=features.get(l.id),ins=T.code(feat?.ins??l.ins);
   if(!coating&&(!ins||ins==='N'))return;
   const temp=p.legacy?.applyConditions?T.trim(r.index.medium(l.media)?.工作温度):T.trim(feat?.工作温度);
   input.push({l,item,x,feat,ins,temp,raw});
  };
  const lineMap=new Map();
  for(const l of p.lines){
   lineMap.set(l.id,l);
   for(const it of l.items){
    if(it.cat!=='AGZ')continue;
    const valid=active.get(it.id);known.add(it.id);
    if(valid){add(l,it,valid,'已录');continue}
    if(p.formal?.[it.id+':AGZ']?.hide)continue;
    if(!T.trim(it.qty)||(T.validLength(it.qty)&&Number(it.qty)===0)){
     add(l,it,{...T.resolve(l,it,r.index),qty:0},T.trim(it.qty)?'零':'空白');
    }
   }
  }
  for(const x of active.values())if(!known.has(x.id)&&lineMap.has(x.lineId))add(lineMap.get(x.lineId),{},x,'已录');
  return input;
 }
 function duplicateEquipment(equipment=[]){
  const seen=new Set(),duplicates=new Set();
  for(const row of equipment){
   const tag=T.code(row.设备位号);if(!tag)continue;
   if(seen.has(tag))duplicates.add(tag);
   seen.add(tag);
  }
  return duplicates;
 }
 function distinctEquipment(p,missing){
  const duplicates=duplicateEquipment(p.equipment);
  for(const tag of duplicates)missing.push(tag+' 设备位号重复，该位号所有自动行暂停。多台同型设备请在台数栏填写。');
  return (p.equipment||[]).filter(x=>!duplicates.has(T.code(x.设备位号)));
 }
 T.duplicateEquipment=duplicateEquipment;
 function observedAux(p,cat){
  const th=p.thermal||{},co=p.paint||{},rows=[],missing=[],audit=[];
  const f4=x=>Number(Number(x).toFixed(4)).toFixed(4),valid=(x)=>/^\d+(\.\d+)?$/.test(T.trim(x))&&Number(x)>0;
  const add=(tag,name,spec,n,unit,note,source,attrs={})=>{
   if(!name||!(n>0&&n<=9999999)){missing.push(tag+' 缺材料名称或数量超限');return}
   const qty=String(Number(f4(n)));if(!Number(qty)){missing.push(tag+' 理论量不足 0.0001，请核定用量');return}
   rows.push({id:T.uid(),cat,tag,name:T.trim(name),spec,qty,unit,material:'',standard:'',note,source,...attrs});
  };
  if(cat==='EINS'){
   for(const eq of distinctEquipment(p,missing)){
    const D=+eq.直径/1000,L=+eq.直筒高度/1000,t=+eq.保温厚度/1000,k=+eq.台数;
    const A=Number(eq.封头保温面积||0),tag=eq.设备位号;
    const ins=T.code(eq.保温代号),name=ins.startsWith('C')?th.ecold:th.ehot;
    if(!tag||!(D>0&&L>0&&t>0&&Number.isInteger(k)&&k>0&&A>=0)||!/^[HC]/.test(ins)){missing.push((tag||'设备')+' 缺尺寸、台数、厚度或 H/C 代号');continue}
    if([eq.椭圆封头,eq.平封头].some(c=>T.trim(c)&&!T.validCount(c))){missing.push(tag+' 封头和平盖个数需为非负整数');continue}
    const capped=Number(eq.椭圆封头)>0||Number(eq.平封头)>0;
    const measured=valid(eq.核定面积)&&valid(eq.核定体积);
    if((T.trim(eq.核定面积)||T.trim(eq.核定体积))&&!measured){missing.push(tag+' 请同时填写核定总面积和总体积');continue}
    if(capped&&!A&&!measured){missing.push(tag+' 有封头或平盖，需提供单台封头合计面积或核定总量');continue}
    const area=measured?+eq.核定面积:(Math.PI*(D+2*t)*L+A)*k;
    const vol=measured?+eq.核定体积:(Math.PI*(D+t)*L+A)*t*k;
    const src='设备 '+tag,desc=measured?'核定总量':'筒体几何量，封头按输入面积估算';
    const cover=T.trim(eq.保护面积);
    const areaCover=!cover?area:valid(cover)?Number(cover):T.validOutputQty(cover,'m²','EINS')&&Number(cover)===0?0:null;
    if(th.ecover&&areaCover===null)missing.push(tag+' 保护面积无效，未计保护层。填 0 表示明确不计，空白按展开面积估算。');
    audit.push({tag,name,description:eq.设备名称||'',spec:'DN'+eq.直径+'X'+eq.直筒高度,count:String(k),temp:eq.介质温度||'',ins,layers:eq.层数||'',thickness:eq.保温厚度,area:f4(area),volume:f4(vol),note:desc});
    add(tag,name,'厚度'+eq.保温厚度,area,'m²',desc,src,{volume:f4(vol),kind:'insulation'});
    if(th.ecover&&areaCover>0)add(tag,th.ecover,th.ecoat?'厚度'+th.ecoat:'',areaCover,'m²',valid(eq.保护面积)?'核定保护层面积':'未计搭接，展开面积',src,{kind:'cover'});
   }
   return {rows,missing,audit};
  }
  const r=T.build(p);
  for(const {l,item,x,feat,ins,temp,raw} of pipeInputs(p,cat,r)){
   const cls=ins[0],L=x.qty;
   const od=T.normalize(x.spec).match(/^(?:Φ|φ|Ø)?\s*(\d+(?:\.\d+)?)\s*×/i);
   if(!od||!(Number(od[1])>0)||x.unit!=='m'){if(L)missing.push(l.tag+' 缺管外径或管长单位非 m');continue}
   const D=Number(od[1])/1000;
   const meta={tag:l.tag,source:x.id,spec:x.spec,grade:x.grade,dn:x.dn,od:od[1],ins,length:String(L),temp,input:raw};
   if(cat==='COAT'){
    const area=Math.PI*D*L,row={...meta,area:f4(area),primed:'',finished:'',note:'直管外壁'};
    if(!co.primer&&!co.finish){missing.push(l.tag+' 未设置涂层');continue}
    for(const key of ['primer','finish']){
     if(!co[key]||key==='finish'&&co.skipInsulatedFinish&&['H','C'].includes(cls))continue;
     const rate=Number(co[key+'Rate']),layers=co.rateUnit==='g'?Number(co[key+'Layers']):1;
     if(!valid(co[key+'Rate'])||!Number.isInteger(layers)||layers<=0||layers>999){missing.push(l.tag+' '+co[key]+' 缺有效单耗或层数');continue}
     const quantity=area*rate*layers/(co.rateUnit==='g'?1000:1);
     row[key==='primer'?'primed':'finished']=f4(quantity);row[key]=co[key];row[key+'Layers']=co.rateUnit==='g'?String(layers):'';
     if(L>0)add(l.tag,co[key],'',quantity,'kg',co.rateUnit==='g'?rate+' g/m²/层 × '+layers+' 层':'总单耗 '+rate+' kg/m²',x.id,{area:f4(area),kind:key});
    }
    audit.push(row);
   }else{
    if(!['H','C'].includes(cls)){missing.push(l.tag+' 需核实隔热代号 '+ins);continue}
    const prefix=cls.toLowerCase(),lo=+th[prefix+'1'],hi=+th[prefix+'2'],dn=Number(x.dn);
    const manual=T.trim(item.insThickness)||T.trim(feat?.隔热厚度);
    if(!manual&&!(lo>0&&hi>lo)){missing.push(l.tag+' 须设置'+cls+'的厚度分档');continue}
    const specT=manual||th[prefix+'t'+(dn<=lo?1:dn<=hi?2:3)];
    const t=Number(specT)/1000;
    if(!valid(specT)){missing.push(l.tag+' 缺隔热厚度');continue}
    const material=T.trim(item.thermal)||T.trim(feat?.隔热材料)||T.trim(th[prefix+'name']);
    if(!material){missing.push(l.tag+' 缺隔热材料');continue}
    let shellDN=x.dn;
    if(item.traced){
     const map=(p.db.tracing||[]).filter(q=>String(q.DN1)===x.dn);
     shellDN=T.trim(item.shellDN)||(map.length===1?map[0].DN2:'');
     if(!/^[1-9]\d{0,4}$/.test(shellDN)||+shellDN<=dn){missing.push(l.tag+' 伴热选径没有唯一可用对应值，请手填管壳 DN');continue}
    }
    const area=Math.PI*(D+2*t)*L,volume=Math.PI*(D+t)*t*L;
    const note=item.traced?'伴热仅调整管壳 DN，几何量未计伴管':'直管几何量';
    const layers=T.trim(item.layers)||(Number(specT)<=80?'1':'');
    if(!layers&&L)missing.push(l.tag+' 隔热厚度超过旧样例单层范围，需核实层数');
    audit.push({...meta,shellDN,thickness:String(specT),name:material,layers,area:f4(area),volume:f4(volume),note});
    if(L>0){
     add(l.tag,material,'DN'+shellDN+',厚度'+specT,L,'m',note,x.id,{kind:'insulation',ins,area:f4(area),volume:f4(volume)});
     if(th.pcover)add(l.tag,th.pcover,th.pcoat?'厚度'+th.pcoat:'',area,'m²','外护层，未计搭接',x.id,{kind:'cover',ins});
    }
   }
  }
  return {rows,missing,audit};
 }
 function auxRows(p,cat){
  if(p.version>=2)return observedAux(p,cat);
  const setup=p.thermal||{},paint=p.paint||{},rows=[],missing=[];
  const qty=n=>String(Number(n.toFixed(3)));
  const add=(tag,name,spec,n,unit,note,source)=>{
   if(!name||!Number.isFinite(n)||n<=0||n>9999999){missing.push(tag+' 缺材料名称或计算数据无效');return}
   rows.push({id:T.uid(),cat,tag,name,spec,qty:qty(n),unit,material:'',standard:'',note,source});
  };
  if(cat==='EINS'){
   for(const eq of distinctEquipment(p,missing)){
    const D=Number(eq.直径)/1000,L=Number(eq.直筒高度)/1000,t=Number(eq.保温厚度)/1000,k=Number(eq.台数);
    const A=Number(eq.封头保温面积||0);
    if(!eq.设备位号||!(D>0&&L>0&&t>0&&Number.isInteger(k)&&k>0&&A>=0)){missing.push((eq.设备位号||'设备')+' 尺寸、厚度或台数不全');continue}
    if((Number(eq.椭圆封头)>0||Number(eq.平封头)>0)&&!(A>0)){missing.push(eq.设备位号+' 封头需补单台表面积');continue}
    const ins=(eq.保温代号||'').toUpperCase();
    if(!['H','C'].includes(ins[0])){missing.push(eq.设备位号+' 保温代号未识别');continue}
    const name=ins[0]==='C'?setup.ecold:setup.ehot,ref='设备 '+eq.设备位号;
    add(eq.设备位号,name,'δ'+eq.保温厚度,(Math.PI*(D+t)*L+A)*t*k,'m³','直筒几何量，封头按输入面积近似',ref);
    if(setup.ecover)add(eq.设备位号,setup.ecover,setup.ecoat?'δ'+setup.ecoat:'',(Math.PI*(D+2*t)*L+A)*k,'m²','外护层展开面积',ref);
   }
  }else {
   const build=T.build(p);
   const source=new Map(p.lines.map(l=>[l.id,l]));
   for(const x of build.usable.filter(x=>x.cat==='AGZ'&&x.qty>0)){
    const l=source.get(x.lineId);if(!l)continue;
    const cls=T.code(l.ins)[0];
    if(cat==='PINS'&&(!cls||l.ins==='N'))continue;
    const m=T.normalize(x.spec).match(/^(?:Φ|φ|Ø)?\s*(\d+(?:\.\d+)?)\s*×/i);
    if(!m||Number(m[1])<=0||x.unit!=='m'){missing.push(l.tag+' 缺管外径或长度单位不是 m');continue}
    const D=Number(m[1])/1000,L=x.qty;
    if(cat==='COAT'){
     if(!paint.allPaint&&Array.isArray(paint.lines)&&!paint.lines.includes(l.id))continue;
     const area=Math.PI*D*L;
     if(!paint.primer&&!paint.finish){missing.push(l.tag+' 未设定涂层');continue}
     for(const k of ['primer','finish']){
      if(!paint[k])continue;
      const rate=Number(paint[k+'Rate']);
      if(!(rate>0)){missing.push(l.tag+' 缺少涂料单耗');continue}
      add(l.tag,paint[k],'',area*rate,'kg','管外表面 '+qty(area)+' m²，单耗 '+rate+' kg/m²',x.id);
     }
    }else{
     const prefix=cls==='C'?'c':'h',low=Number(setup[prefix+'1']),high=Number(setup[prefix+'2']);
     if(!['C','H'].includes(cls)||!(low>0&&high>low)){missing.push(l.tag+' 需设置 H/C 分档参数');continue}
     const t=Number(setup[prefix+'t'+(Number(x.dn)<=low?1:Number(x.dn)<=high?2:3)])/1000;
     if(!(t>0)){missing.push(l.tag+' 绝热厚度未填');continue}
     add(l.tag,setup[prefix+'name'],'δ'+qty(t*1000),Math.PI*(D+t)*t*L,'m³','直管几何量，未计管件',x.id);
     if(setup.pcover)add(l.tag,setup.pcover,setup.pcoat?'δ'+setup.pcoat:'',Math.PI*(D+2*t)*L,'m²','直管外护层展开面积',x.id);
    }
   }
  }
  return {rows,missing};
 }
 function previousAuxSource(p,cat,details){
  if(cat==='EINS')return {equipment:p.equipment||[],settings:p.thermal||{}};
  if(p.version>=2){
   const wanted=new Map();for(const l of p.lines)for(const it of l.items)if(it.cat==='AGZ')wanted.set(it.id,it);
   return {settings:(cat==='PINS'?p.thermal:p.paint)||{},tracing:cat==='PINS'?(p.db.tracing||[]):[],info:p.features||{},temps:p.media.map(x=>[x.物料代号,x.工作温度||'']),pipes:details.filter(x=>x.cat==='AGZ'&&x.qty>0).map(x=>[x.lineId,x.id,x.tag,x.dn,x.spec,x.unit,x.qty]),input:p.lines.map(l=>[l.id,l.ins,l.items.filter(it=>wanted.has(it.id)).map(x=>[x.id,x.traced||false,x.shellDN||'',x.thermal||'',x.insThickness||'',x.layers||'',x.qty])])};
  }
  const ins=new Map(p.lines.map(l=>[l.id,l.ins]));
  return {settings:cat==='PINS'?p.thermal:p.paint,pipes:details.filter(x=>x.cat==='AGZ'&&x.qty>0).map(x=>[x.lineId,x.id,x.tag,x.dn,x.spec,x.unit,x.qty,ins.get(x.lineId)])};
 }
 function auxSource(p,cat,details,ctx){
  if(p.version<2)return previousAuxSource(p,cat,details);
  const th=p.thermal||{},co=p.paint||{};
  const take=(obj,keys)=>keys.map(k=>obj[k]??'');
  if(cat==='EINS')return {schema:'2.1',equipment:p.equipment||[],settings:take(th,['ehot','ecold','ecover','ecoat'])};
  const context=ctx||T.build(p),isIns=cat==='PINS';
  const settings=isIns?
   take(th,['hname','cname','h1','h2','c1','c2','ht1','ht2','ht3','ct1','ct2','ct3','pcover','pcoat']):
   take(co,['primer','finish','primerRate','finishRate','rateUnit','primerLayers','finishLayers','skipInsulatedFinish']);
  const tracedDNs=new Set();
  const inputs=pipeInputs(p,cat,context).map(({item,x,feat,ins,temp,raw})=>{
   if(isIns&&item.traced&&!T.trim(item.shellDN))tracedDNs.add(x.dn);
   const row=[x.id,x.lineId,x.tag,x.dn,x.grade,x.spec,x.unit,x.qty,raw,ins,temp];
   if(isIns)row.push(!!item.traced,item.shellDN||'',item.thermal||feat?.隔热材料||'',item.insThickness||feat?.隔热厚度||'',item.layers||'');
   return row;
  }).sort((a,b)=>a[0]<b[0]?-1:a[0]>b[0]?1:0);
  const tracing=(p.db.tracing||[]).filter(pair=>tracedDNs.has(String(pair.DN1)));
  return {schema:'2.1',settings,inputs,tracing};
 }
 function auxMatches(p,cat,base,ctx){
  if(base?.schema==='2.1')return JSON.stringify(base)===JSON.stringify(auxSource(p,cat,ctx.usable,ctx));
  // Older snapshots store whole settings and ordered arrays. Ignore only their presentation order.
  const normalize=x=>{
   if(!x||!Array.isArray(x.pipes))return x;
   const ordered=rows=>rows.slice().sort((a,b)=>String(a[0]).localeCompare(String(b[0]))||String(a[1]).localeCompare(String(b[1])));
   return {...x,pipes:ordered(x.pipes),...(Array.isArray(x.input)?{input:ordered(x.input)}:{})};
  };
  return JSON.stringify(normalize(base))===JSON.stringify(normalize(previousAuxSource(p,cat,ctx.usable)));
 }
 function refreshAux(p,k,result){
  const report=T.build(p);
  const base=auxSource(p,k,report.usable,report);
  p.extra=p.extra.filter(x=>x.cat!==k||!x.source).concat(result.rows);
  (p.specTrace??={})[k]=result.missing;
  (p.auxAudit??={})[k]=result.audit||[];
  (p.auxSources??={})[k]=T.copy(base);
 }
 Object.assign(T,{auxRows,auxSource,auxMatches,refreshAux});
})(MTO);

if(typeof module!=='undefined')require('./editions.js')(MTO,require('./installed.json'),require('./library.json'));
else installEditions(MTO,window.TC_INSTALLED,window.BASELIB);

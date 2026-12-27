'use strict';
const TableIO={};
if(typeof module!=='undefined')module.exports=TableIO;
else globalThis.TableIO=TableIO;
(function(IO,T,Zip){
 const cat=c=>T.categories[c]||c;
 const outputNames={total:'总材料表',parts:'管段材料表',features:'管道特性表',PINS:'管道绝热表',EINS:'设备绝热表',COAT:'管道防腐表'};
 function reportFactory(p,r){
  const problem=r.issues.filter(x=>x.level==='error').length;
  return (name,header,rows)=>({name,header,rows,subtitle:[p.name,p.no,'版次 '+p.revision,p.sample?'演示数据':'工程草稿',problem+' 项缺失或错误，'+(r.issues.length-problem)+' 项待核'].filter(Boolean).join(' / ')});
 }
 // All material outputs use the same validated rows. Editable grids also show excluded rows.
 function materialSheet(p,r,k,report=reportFactory(p,r)){
  const material=['类别','名称','技术规格','DN','管道等级','PN','材料','等级或表面处理','标准号','单位'];
  const values=x=>[cat(x.cat),x.name,x.spec,x.dn,x.grade,x.pn,x.material,x.strength,x.standard,x.unit];
  if(k==='total')return report('总材料表',[...material,'原数量','系数','计入量','备注','来源数','单重','总重','调整说明'],r.totals.filter(x=>!p.hideZeros||x.adjusted!==0).map(x=>[...values(x),x.qty,x.factor,x.adjusted,x.note,x.sources.length,x.weight||'',x.weight?Number((x.weight*x.adjusted).toFixed(3)):'',x.changed?'总表手工调整':'']));
  if(k==='parts'){
   const byLine=new Map(p.lines.map(l=>[l.id,l]));
   return report('管段材料表',['管段编号',...material,'数量','备注','查表依据','起点','终点','单重','总重'],orderedDetails(p,r).map(x=>[x.tag,...values(x),x.qty,x.note,x.ref,byLine.get(x.lineId).start,byLine.get(x.lineId).end,x.weight||'',x.weight?Number((x.weight*x.qty).toFixed(3)):'']));
  }
  if(k==='features'){
   const ft=['管道规格','介质名称','介质状态','工作压力','工作温度','设计压力','设计温度','压力管道代号','试验介质','试验压力','焊缝检测','泄漏试验','清洗介质','隔热材料','隔热厚度','内外防护','流程尾号','备注'];
   return report('管道特性表',['管段编号','起点','终点','物料代号','管道等级','DN','保温代号',...ft],r.features.map(x=>[x.tag,x.start,x.end,x.media,x.grade,x.dn,x.ins,...ft.map(k=>x[k])]));
  }
  if(!Object.hasOwn(outputNames,k))throw Error('未知的成果表');
  return report(cat(k)+'表',['管号或位号','名称','技术规格','材料','标准号','数量','单位','备注'],r.usable.filter(x=>x.cat===k).map(x=>[x.tag,x.name,x.spec,x.material,x.standard,x.qty,x.unit,x.note]));
 }
 function schedules(p,r){
  const report=reportFactory(p,r);
  const sheets=[
   ...Object.keys(outputNames).map(k=>materialSheet(p,r,k,report)),
   report('核对清单',['管段编号','类别','状态','问题'],r.issues.map(x=>[x.tag,cat(x.cat),x.level==='error'?'缺失或错误':'待核',x.msg])),
   report('录入底稿',['管段编号','起点','终点','类别','数量','单位','DN 覆盖','等级覆盖','手填名称','手填规格','手填材料','手填标准','手填 PN','连接副数','垫片厚度','备注','行标识'],
      p.lines.flatMap(l=>l.items.map(x=>[l.tag,l.start,l.end,cat(x.cat),T.validLength(x.qty)?Number(x.qty):x.qty,x.unit,x.dn,x.grade,x.name,x.spec,x.material,x.standard,x.pn,x.joints,x.gasket,x.note,x.id]))),
   report('汇总追溯',['总表序号','类别','名称','技术规格','管段或设备编号','来源数量','单位','查表依据'],r.totals.filter(x=>!p.hideZeros||x.adjusted!==0).flatMap((x,i)=>x.sources.map(q=>[i+1,cat(x.cat),x.name,x.spec,q.tag,q.qty,x.unit,q.ref]))),
   report('工程说明',['项目','内容'],[
    ['工程名称',p.name],['工程编号',p.no],['设计人',p.designer],['版次',p.revision],['数据来源',p.db.name+'，含本项目调整'],
    ['用途',p.sample?'演示工程，无实际设计含义':'统计草稿，需按项目批准文件复核'],
    ['汇总键',p.grouping==='visible'?'试算按类别、名称、规格、材料或等级、单位和备注分组。不同等级可能合并。':'按类别、管道等级、DN、PN、名称、规格、材质、等级、标准号、单位、备注及单重分组。'],
    ['空值','空白或无效数量列在核对清单中，不进入汇总。零表示确认不需要。'],
    ['配套件',p.takeoff==='observed'?'按法兰数量栏和表定用量试算。手填副数优先，单片或成副请按项目核实。':'连接副数由人工指定，留空不配套。'],
    ['紧固件显示',p.hideDetailedBolts?'仅在分表中隐藏螺栓和螺母。总表与配套表仍保留。':'分表和总表均列出有效配套件。'],
    ['库选择',p.db.publicDemo?'虚构教学库，仅供验证功能，不用于实际选材和采购。':p.db.id==='patched'?'使用试配库，按文件名替换或新增修订表，使用前须核对。':p.db.name],
    ['导入来源',p.legacy?p.legacy.title+' 。单一阶段重算，其余为历史对照。':'本版工程'],
    ['待补材料',r.held.length+' 行未进入总表及分表。检查清单另含空数量等事项。'],
    ['系数','原数量乘名称与材料对应的系数。件数向上取整，连续量一般保留三位，2.x 绝热和涂料数据保留四位。数值按导出时的项目快照保存。'],
    ['条件','压力和温度仅转录项目填写的数据，单位分别为 MPa 和 ℃。没有根据历史参数自动计算试验压力。'],
    ['追溯','汇总追溯中的序号对应总材料表初始行序，从 1 开始。表内单位和标准需核对。']
   ])
  ];
  const state={ok:'已计入',zero:'明确零量',blank:'空白待确认',held:'未计入',removed:'正式表已移除'};
  const codeOf=c=>T.original(c);
  const st=exchange(p,r,'GDTXB');
  sheets.push(report('待补材料',['管号或位号','类别','名称','DN','管道等级','原始量','单位','原因','行标识'],r.held.map(x=>[x.tag,cat(x.cat),x.name,x.dn,x.grade,x.qty,x.unit,x.hold,x.id])));
  sheets.push(report('法兰配套',['管号','管道等级','DN','PN','法兰量','计量依据','配套基数','垫片','螺栓表定','螺母表定','应配栓数','应配母数','表名','记录号','核对','说明'],
   r.fits.map(x=>[x.tag,x.grade,x.dn,x.pn,x.qty,x.auto?'法兰栏试算':'手填副数',x.basis,x.gasket,x.rateB,x.rateN,x.bolt,x.nut,x.table,x.record,x.state,x.note])));
  sheets.push(report('数量状态',['管段编号','排序号','底稿数量原文','处理状态','说明','旧表原行','行标识'],r.draft.map(x=>[x.tag,codeOf(x.cat),x.raw,state[x.status],x.reason,x.source,x.id])));
  for(const [k,n] of [['PINS','管道隔热复算'],['EINS','设备隔热复算'],['COAT','防腐复算']]){
   const rr=r.stale.includes(k)?[]:p.auxAudit?.[k]||[];
   if(k==='COAT')sheets.push(report(n,['管号','管规格','外径mm','管长m','介质温度','外表面积m²','底漆','底漆层数','底漆kg','面漆','面漆层数','面漆kg','原始量状态'],
    rr.map(x=>[x.tag,x.spec,+x.od,+x.length,x.temp,+x.area,x.primer,x.primerLayers,x.primed===''?'':+x.primed,x.finish,x.finishLayers,x.finished===''?'':+x.finished,x.input])));
   else sheets.push(report(n,['管号或设备','规格','管长或台数','温度','隔热码','材料','层数','厚度mm','面积m²','体积m³','管壳DN','依据','原始量状态'],
    rr.map(x=>[x.tag,x.spec,Number(x.length??x.count),x.temp,x.ins,x.name,x.layers,+x.thickness,+x.area,+x.volume,x.shellDN,x.note,x.input])));
  }
  if(r.archive){
   sheets.push(report('旧表对账',['管号','排序号','DN','等级','名称','旧底稿','旧正式','旧最终','本次分表量','旧表原行（底/正/终）','差别'],[...r.archive.trace.values()].flat().map(q=>[q.tag,codeOf(q.cat),q.dn,q.grade,q.name,q.draft,q.formal,q.final,q.now,q.rows,q.flag])));
   sheets.push(report('原表工况对照',['管号','旧特性行','本段起点','本段终点','原特性起点','原特性终点','端点核对','压力表候选','原特性代号','当前代号','原表代号核对'],r.legacyConditions));
   sheets.push(report('历史总表比对',['旧总表行','类别','名称','规格','材料','单位','原数','本次原量','结果'],r.archive.totals.map(q=>[q.row,codeOf(q.cat),q.name,q.spec,q.material,q.unit,q.qty,q.now,q.reason||(q.same?'相符':'待查')])));
  }
  return sheets;
 }
 function parseCSV(raw,sep=','){
  const arr=[];let row=[],v='',quoted=false;
  raw=String(raw).replace(/^\uFEFF/,'');
  for(let i=0;i<raw.length;i++){
   const t=raw[i];
   if(t==='"'){if(quoted&&raw[i+1]==='"'){v+='"';i++}else quoted=!quoted;}
   else if(!quoted&&t===sep){row.push(v);v=''}
   else if(!quoted&&(t==='\r'||t==='\n')){row.push(v);if(row.some(x=>x.trim()))arr.push(row);v='';row=[];if(t==='\r'&&raw[i+1]==='\n')i++;}
   else v+=t;
  }
  if(quoted)throw Error('引号未闭合');
  row.push(v);if(row.some(x=>x.trim()))arr.push(row);
  return arr;
 }
 const csv=sheet=>'\uFEFF'+[sheet.header,...sheet.rows].map(r=>r.map(v=>{
  let s=String(v??'');if(typeof v!=='number'&&/^[\s]*[=+@-]/.test(s))s="'"+s;
  return '"'+s.replace(/"/g,'""')+'"';
 }).join(',')).join('\r\n');
 const xml=s=>String(s??'').replace(/[\u0000-\u0008\u000b\u000c\u000e-\u001f\ufffe\uffff]/g,'').replace(/&/g,'&amp;').replace(/</g,'&lt;').replace(/>/g,'&gt;').replace(/"/g,'&quot;');
 const col=i=>i>=26?col(Math.floor(i/26)-1)+String.fromCharCode(65+i%26):String.fromCharCode(65+i);
 const width=v=>[...String(v??'')].reduce((n,c)=>n+(c.charCodeAt(0)>255?2:1),0);
 function worksheet(s){
  const last=col(s.header.length-1),end=s.rows.length+3;
  const widths=s.header.map((t,i)=>Math.min(72,Math.max(13,width(t)+5,s.rows.reduce((m,r)=>Math.max(m,width(r[i])+3),0))));
  const rows=[[s.name],[s.subtitle||'统材助手 • 项目数据'],s.header,...s.rows];
  const body=rows.map((r,i)=>{
   const h=i===0?30:i<=2?24:Math.min(200,18*Math.max(1,...r.map((v,k)=>Math.ceil(width(v)/(widths[k]-2)))));
   return '<row r="'+(i+1)+'" ht="'+h+'" customHeight="1">'+r.map((v,j)=>{
    const num=typeof v==='number'&&Number.isFinite(v),sty=i<3?[1,2,3][i]:num?5:4;
    const start='<c r="'+col(j)+(i+1)+'" s="'+sty+'"';
    return num?start+'><v>'+v+'</v></c>':start+' t="inlineStr"><is><t xml:space="preserve">'+xml(v)+'</t></is></c>';
   }).join('')+'</row>';
  }).join('');
  const view='<sheetViews><sheetView workbookViewId="0" showGridLines="0"><pane xSplit="1" ySplit="3" topLeftCell="B4" activePane="bottomRight" state="frozen"/></sheetView></sheetViews>';
  return '<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">'+view+'<cols>'+widths.map((w,i)=>'<col min="'+(i+1)+'" max="'+(i+1)+'" width="'+w+'" customWidth="1"/>').join('')+'</cols><sheetData>'+body+'</sheetData>'+
   '<autoFilter ref="A3:'+last+end+'"/><mergeCells count="2"><mergeCell ref="A1:'+last+'1"/><mergeCell ref="A2:'+last+'2"/></mergeCells><pageMargins left="0.28" right="0.28" top="0.45" bottom="0.45" header="0.2" footer="0.2"/><pageSetup orientation="landscape" paperSize="9" fitToWidth="1" fitToHeight="0"/></worksheet>';
 }
 const styles='<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><numFmts count="1"><numFmt numFmtId="164" formatCode="[=0]0;[&lt;1]0.000;General"/></numFmts><fonts count="3">'+
  ['<sz val="10"/><color rgb="FF1C333A"/>','<b/><sz val="16"/><color rgb="FF105C57"/>','<b/><sz val="10"/><color rgb="FFFFFFFF"/>'].map(q=>'<font>'+q+'<name val="Microsoft YaHei"/></font>').join('')+
  '</fonts><fills count="3"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill><fill><patternFill patternType="solid"><fgColor rgb="FF176C6B"/><bgColor indexed="64"/></patternFill></fill></fills>'+
  '<borders count="2"><border/><border><bottom style="thin"><color rgb="FFD8E4E3"/></bottom></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="6">'+
  [0,1,0,2,0,0].map((f,i)=>'<xf xfId="0" fontId="'+f+'" fillId="'+(i===3?2:0)+'" borderId="'+(i>=4?1:0)+'" numFmtId="0" applyAlignment="1" applyFill="1" applyFont="1" applyBorder="1"><alignment vertical="center" horizontal="'+(i===5?'right':i===3?'center':'left')+'" wrapText="'+(i===4?1:0)+'"/></xf>').join('')+
  '</cellXfs><cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>';
 async function xlsx(sheets){
  const z=new Zip(),prefix='<?xml version="1.0" encoding="UTF-8" standalone="yes"?>';
  const type='http://schemas.openxmlformats.org/officeDocument/2006/relationships/',rel='http://schemas.openxmlformats.org/package/2006/relationships',mime='application/vnd.openxmlformats-officedocument.spreadsheetml.';
  const file=(n,v)=>z.file(n,prefix+v);
  file('_rels/.rels','<Relationships xmlns="'+rel+'"><Relationship Id="rId1" Type="'+type+'officeDocument" Target="xl/workbook.xml"/></Relationships>');
  const entries=[['workbook.xml','sheet.main'],['styles.xml','styles'],...sheets.map((s,i)=>['worksheets/sheet'+(i+1)+'.xml','worksheet'])];
  file('[Content_Types].xml','<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/>'+entries.map(([p,k])=>'<Override PartName="/xl/'+p+'" ContentType="'+mime+k+'+xml"/>').join('')+'</Types>');
  file('xl/workbook.xml','<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="'+type.slice(0,-1)+'"><sheets>'+sheets.map((s,i)=>'<sheet name="'+xml(s.name)+'" sheetId="'+(i+1)+'" r:id="rId'+(i+1)+'"/>').join('')+'</sheets></workbook>');
  file('xl/_rels/workbook.xml.rels','<Relationships xmlns="'+rel+'">'+[...entries.slice(2),entries[1]].map(([p,k],i)=>'<Relationship Id="rId'+(i+1)+'" Type="'+type+k+'" Target="'+p+'"/>').join('')+'</Relationships>');
  file('xl/styles.xml',styles);
  sheets.forEach((s,i)=>file('xl/worksheets/sheet'+(i+1)+'.xml',worksheet(s)));
  return z.generateAsync({type:'uint8array',compression:'DEFLATE'});
 }
 const keyNames={ZCL:'总材料明细表',FCL:'管段材料明细表',GDTXB:'管道特性表',GDGRCL:'管道绝热材料一览表',SBGRCL:'设备绝热材料一览表'};
 const mapName={'总材料表':'ZCL','管段材料表':'FCL','管道特性表':'GDTXB','管道绝热表':'GDGRCL','设备绝热表':'SBGRCL'};
 const featureHeader=['序号','管段号','管道规格','管道等级','压力管道级别','介质名称','介质状态','起点','终点','工作表压','工作温度','设计表压','设计温度','绝热代号','绝热材料','厚度','内外防护','试压介质','试验压力','焊缝检测','泄漏试验','清洗介质','流程尾号','备注'];
 const featureKeys=['tag','管道规格','grade','压力管道代号','介质名称','介质状态','start','end','工作压力','工作温度','设计压力','设计温度','ins','隔热材料','隔热厚度','内外防护','试验介质','试验压力','焊缝检测','泄漏试验','清洗介质','流程尾号','备注'];
 const categories=['AGZ','BFM','CWT','DGJ','EQT','FFL','GSK','BLT','NUT'];
 function orderedDetails(p,r,showAll=false){
  const order=new Map(p.lines.map((l,i)=>[l.id,i]));
  return r.usable.filter(x=>x.lineId&&(showAll||!p.hideDetailedBolts||!['BLT','NUT'].includes(x.cat)))
   .sort((x,y)=>order.get(x.lineId)-order.get(y.lineId)||categories.indexOf(x.cat)-categories.indexOf(y.cat)||Number(x.dn)-Number(y.dn));
 }
 function exchange(p,r,key){
  const name=keyNames[key];if(!name)throw Error('请选择总表、分表、特性表或两张绝热表');
  const total=key==='ZCL',rows=[];
  if(key==='GDGRCL'&&r.stale.includes('PINS')||key==='SBGRCL'&&r.stale.includes('EINS'))throw Error('绝热数据已变化，请先刷新原附表再出图');
  if(key==='GDTXB')return {key,name,header:featureHeader,rows:r.features.map((q,i)=>[i+1,...featureKeys.map(f=>q[f]||'')]),first:31,next:35};
  if(key==='GDGRCL'){
   const header=['序号','管道代号','管道规格','管道长度','介质温度','绝热代号','绝热材料','层数','厚度','表面积','体积','备注'];
   for(const x of p.auxAudit?.PINS||[]){
    const tag=x.tag.endsWith('-'+x.ins)?x.tag.slice(0,-(1+x.ins.length)):x.tag;
    rows.push([rows.length+1,tag,x.spec,x.length,x.temp,x.ins,x.name,x.layers,x.thickness,x.area,x.volume,x.note]);
   }
   return {key,name,header,rows,first:47,next:52};
  }
  if(key==='SBGRCL'){
   const header=['序号','设备位号','设备名称','设备规格','台数','介质温度','绝热代号','绝热材料','层数','厚度','表面积','体积','备注'];
   for(const x of p.auxAudit?.EINS||[])rows.push([rows.length+1,x.tag,x.description,x.spec,x.count,x.temp,x.ins,x.name,x.layers,x.thickness,x.area,x.volume,x.note]);
   return {key,name,header,rows,first:47,next:52};
  }
  const header=['序号','名称','技术规格','材料','数量','单位','单重','总重','备注'];
  const cells=x=>{
   const n=total?x.adjusted:x.qty,w=x.weight&&T.validLength(x.weight)?Number(x.weight):'';
   const remark=[x.standard,x.note,x.material?x.strength:''].filter(Boolean).join(' ');
   return ['',x.name,x.spec||'',x.material||x.strength||'',n,x.unit,w,w!==''?Number((w*n).toFixed(4)):'',remark];
  };
  const heading=(no,n)=>[no,n,'','','','','','',''];
  if(total){
   const groups=[['一','管子',['AGZ']],['二','阀门',['BFM']],['三','管件',['CWT','DGJ','EQT']],['四','法兰',['FFL']],['五','法兰紧固件',['GSK','BLT','NUT']],['六','保温材料',['EINS','PINS']],['七','防腐材料',['COAT']]];
   for(const [no,label,kinds] of groups){
    const found=r.totals.filter(x=>kinds.includes(x.cat)&&(!p.hideZeros||x.adjusted!==0));
    if(!found.length)continue;
    rows.push(heading(no,label));
    if(no==='六'){
     for(const [n,label,fn] of [['1','设备保温材料',x=>x.cat==='EINS'],['2','管道保温材料',x=>x.cat==='PINS'&&!x.cold],['3','管道保冷材料',x=>x.cat==='PINS'&&x.cold]]){
      const sub=found.filter(fn);if(sub.length){rows.push(heading(n,label));for(const x of sub)rows.push(cells(x))}
     }
    }else for(const x of found)rows.push(cells(x));
   }
  }else{
   const groups=new Map();
   for(const x of orderedDetails(p,r)){
    if(!groups.has(x.lineId))groups.set(x.lineId,[]);
    groups.get(x.lineId).push(x);
   }
   let i=0;
   for(const line of p.lines)if(groups.has(line.id)){
    rows.push(heading(++i,line.tag));for(const x of groups.get(line.id))rows.push(cells(x));
   }
  }
  return {key,name,header,rows,first:56,next:64};
 }
 function cadSheet(p,r,which){
  const key=mapName[which];
  if(key){
   const table=exchange(p,r,key);
   if(table.rows.length||!['GDGRCL','SBGRCL'].includes(key))return table;
  }
  const kind=Object.keys(outputNames).find(k=>outputNames[k]===which);
  return kind?materialSheet(p,r,kind):schedules(p,r).find(s=>s.name===which);
 }
 function legacyText(table){
  const key=Object.keys(keyNames).find(k=>keyNames[k]===table.name),width={ZCL:9,FCL:9,GDTXB:24,GDGRCL:12,SBGRCL:13}[key];
  if(!key||table.header.length!==width||table.rows.some(r=>r.length!==width))throw Error('旧 CAD 列位不匹配，请核实表格类型');
  if(!table.rows.length)return '';
  const encode=v=>String(v??'').replace(/Φ|φ|Ø/g,'%%C').replace(/°/g,'%%D').replace(/×/g,'X').replace(/²/g,'2').replace(/³/g,'3').replace(/;/g,'；').replace(/!/g,'！').replace(/[\r\n\t]/g,' ');
  return table.rows.map(x=>x.map(encode).join(';')).join('\r\n')+'\r\n';
 }
 function layoutPlan(sheet){
  const capacity=sheet.first||28,more=sheet.next||28,ranges=[];
  let start=0;do{
   const n=start?more:capacity;
   ranges.push({start,capacity:n,items:sheet.rows.slice(start,start+n)});
   start+=n;
  }while(start<sheet.rows.length);
  return ranges;
 }
 function dxf(sheet,p){
  const tpl=typeof module==='undefined'?window.TCDXF:require('./dxf.json');
  const arr=[];let handle=256,minY=0;
  const next=()=> (handle++).toString(16).toUpperCase();
  function emit(...args){arr.push(...args)}
  const safe=v=>String(v??'').replace(/[\u0000-\u001f\\]/g,' ').replace(/%%C/gi,'Φ').replace(/%%D/gi,'°');
  const entity=type=>emit(0,type,5,next(),330,tpl.model,100,'AcDbEntity',8,'0',100,type==='TEXT'?'AcDbText':'AcDbLine');
  const line=(a,b,c,d)=>{entity('LINE');emit(10,a,20,b,30,0,11,c,21,d,31,0);minY=Math.min(minY,b,d)};
  const text=(x,y,h,s)=>{if(s!==''&&s!=null){entity('TEXT');emit(10,x,20,y,30,0,40,h,1,safe(s),7,'TC',100,'AcDbText')}};
  const pages=layoutPlan(sheet),numPages=pages.length;
  const double=['FCL','ZCL'].includes(sheet.key);
  const printed=sheet.key==='GDTXB'||sheet.key==='GDGRCL'||sheet.key==='SBGRCL';
  const measured=sheet.header.map((x,j)=>Math.min(126,Math.max(24,Math.ceil(Math.max(width(x),sheet.rows.reduce((v,r)=>Math.max(v,width(r[j])),0))*1.9)+6)));
  // Fixed column boundaries for the material sheets. Position 9 starts at 156, as on the form.
  const widths=double?[10,42,38,20,12,10,12,12,30]:measured;
  const block=widths.reduce((a,b)=>a+b,0),W=double?block*2+18:block;
  for(const [page,part] of pages.entries()){
   const ox=page*(W+36),slots=double?2:1,chunk=Math.ceil(part.capacity/slots);
   text(ox,8,4,p.name+'   '+sheet.name+'   第 '+(page+1)+' / '+numPages+' 页   '+(p.sample?'示例':'核对稿'));
   for(let side=0;side<slots;side++){
    const startX=ox+side*(block+18),items=part.items.slice(side*chunk,(side+1)*chunk);
    const data=[sheet.header,...items];
    if(double||printed)while(data.length<chunk+1)data.push(sheet.header.map(()=>''));
    let y=0;line(startX,y,startX+block,y);
    for(const row of data){
     let x=startX;
     const chunks=row.map((v,j)=>{
      const list=[''];for(const c of String(v??'')){if(width(list.at(-1)+c)>(widths[j]-(double?2:5))/(double?1.45:1.85)&&list.at(-1))list.push('');list[list.length-1]+=c;}return list;
     });
     const nLines=Math.max(1,...chunks.map(c=>c.length));
     const h=double?Math.max(8,2+3*nLines):Math.max(printed?7:9,3.5+3.8*nLines);
     chunks.forEach((parts,j)=>{
      line(x,y,x,y-h);
      parts.forEach((v,k)=>text(x+(double?.9:2),y-(double?4.3:5.2)-k*(double?3:3.8),double?2.15:2.65,v));
      x+=widths[j];
     });
     line(x,y,x,y-h);y-=h;line(startX,y,startX+block,y);
    }
   }
  }
  const right=numPages*(W+36)-36;
  const fill={SEED:next(),ENTITIES:arr.join('\n')+'\n',YMIN:minY,XMAX:right,VX:right/2,VY:(14+minY)/2,VH:Math.ceil(Math.max(20-minY,right/1.35)*1.07)};
  return tpl.base.replace(/@@([A-Z]+)@@/g,(_,key)=>String(fill[key])).replace(/\n/g,'\r\n');
 }
 Object.assign(IO,{outputNames,materialSheet,schedules,parseCSV,csv,xlsx,dxf,cadSheet,legacyText,exchange,orderedDetails,featureHeader,featureKeys,keyNames,mapName,layoutPlan});
})(TableIO,typeof module==='undefined'?MTO:require('./engine.js'),typeof module==='undefined'?JSZip:require('jszip'));

(function(IO,T){
 function decode(buf){
  const a=buf instanceof Uint8Array?buf:new Uint8Array(buf);
  if(a[0]===255&&a[1]===254)return new TextDecoder('utf-16le').decode(a);
  if(a[0]===254&&a[1]===255)return new TextDecoder('utf-16be').decode(a);
  try{return new TextDecoder('utf-8',{fatal:true}).decode(a)}catch{return new TextDecoder('gb18030').decode(a)}
 }
 function dbf(buf,file,physical=false,acceptHeader=null){
  const a=new Uint8Array(buf),v=new DataView(a.buffer),decoder=new TextDecoder('gbk',{fatal:true});
  if(a.length<65||![3,48,49,131,245].includes(a[0]))throw Error('未识别的 DBF 类型');
  const n=v.getUint32(4,true),start=v.getUint16(8,true),len=v.getUint16(10,true);
  if(len<2||n>50000||start<65||start+n*len>a.length)throw Error('DBF 表头或记录数异常');
  const names=[];let offset=1;
  for(let i=32;i+32<=start&&a[i]!==13;i+=32){
   const field=decoder.decode(a.slice(i,i+11)).split('\0')[0].trim(),size=a[i+16];
   if(!'CNFLDI'.includes(String.fromCharCode(a[i+11])))throw Error('暂不读取带二进制或备注字段的 DBF');
   if(!size||offset+size>len)throw Error('DBF 字段长度异常');
   if(!field||names.some(x=>x[0]===field)||['__proto__','constructor','prototype'].includes(field))throw Error('DBF 字段名非法或重复');
   names.push([field,offset,size,String.fromCharCode(a[i+11])]);offset+=size;
  }
  if(!names.length||offset!==len)throw Error('DBF 字段宽度不匹配');
  if(acceptHeader&&!acceptHeader(names.map(x=>x[0])))return [];
  const rr=[];
  for(let i=0;i<n;i++){
   const base=start+i*len;if(a[base]===42)continue;
   if(a[base]!==32)throw Error('记录标志位异常 '+file+' #'+(i+1));
   // The shipped equipment insulation DBF includes a header copied as row 1 with a truncated string.
   if(physical&&/^设备隔热材料表\.dbf$/i.test(file)&&i===0){
    const col=names.find(x=>x[0]==='设备位号');
    if(col&&decoder.decode(a.slice(base+col[1],base+col[1]+col[2])).trim()==='设备位号')continue;
   }
   const row=Object.fromEntries(names.map(([k,o,l,t])=>[k,t==='I'&&l===4?String(v.getInt32(base+o,true)):decoder.decode(a.slice(base+o,base+o+l)).replace(/\0/g,'').trim()]));
   if(!Object.values(row).some(Boolean))continue;
   if(physical)row['#']=String(i+1);rr.push(row);
  }
  return rr;
 }
 function headerIndices(header,keys,names=keys){
  const labels=header.map(x=>T.trim(x)),seen=new Set();
  for(const label of labels){
   if(!label)continue;
   if(seen.has(label))throw Error('表头重复：'+label+'。请保留一列后再导入');
   seen.add(label);
  }
  return keys.map((k,j)=>{
   const a=labels.indexOf(k),b=labels.indexOf(names[j]);
   if(a>=0&&b>=0&&a!==b)throw Error('同一字段出现多个表头：'+k+'、'+names[j]);
   return Math.max(a,b);
  });
 }
 function parseLibrary(file,buf,k){
  let data;
  const isDBF=/\.dbf$/i.test(file);
  if(isDBF)data=dbf(buf,file).map(r=>['media','valves','conditions'].includes(k)?IO.mapOldRow(k,r):r);
  else{
   const [head,...tail]=IO.parseCSV(decode(buf)); if(!head)throw Error('表为空');
   headerIndices(head,T.fields[k]);
   data=tail.map((row,n)=>{
    if(row.length!==head.length)throw Error('CSV 第 '+(n+2)+' 行列数与表头不一致');
    return Object.fromEntries(head.map((h,i)=>[h.trim(),(row[i]||'').trim()]));
   });
  }
  if(!data.length)throw Error('没有可导入的非空记录');
  if(isDBF&&T.fields[k].includes('表名'))for(const r of data)r.表名=r.表名||file.replace(/\.dbf$/i,'');
  const miss=T.fields[k].filter(q=>!(q in data[0]));
  if(miss.length)throw Error('当前表头不匹配，缺少 '+miss.join('、'));
  return data;
 }
 Object.assign(IO,{decode,dbf,parseLibrary,headerIndices});
})(TableIO,typeof module==='undefined'?MTO:require('./engine.js'));

(function(IO,Zip){
 async function readXlsx(bytes,sheetName,matchHeader){
  if(bytes.byteLength>20000000)throw Error('工作簿文件过大，请拆分后导入');
  const z=await Zip.loadAsync(bytes),limit=16*1024*1024;
  let remaining=64*1024*1024;
  const read=async path=>{
   const f=z.file(path);if(!f)throw Error('未找到工作簿中的 '+path);
   if(f._data.uncompressedSize>limit||f._data.uncompressedSize>remaining)throw Error('表格数据过大，请用分表导入');
   const s=await f.async('string');remaining-=f._data.uncompressedSize;
   if(s.length>limit||/<!DOCTYPE/i.test(s))throw Error('暂不支持此文档结构');
   const doc=new DOMParser().parseFromString(s,'application/xml');
   if(doc.getElementsByTagName('parsererror').length)throw Error('工作表解析失败');
   return doc;
  };
  const all=(root,tag)=>Array.from(root.getElementsByTagNameNS('*',tag));
  const wb=await read('xl/workbook.xml'),refs=await read('xl/_rels/workbook.xml.rels');
  const sheets=all(wb,'sheet'),names=Array.isArray(sheetName)?sheetName:[sheetName];
  if(!sheets.length)throw Error('工作簿中没有数据表');
  const named=sheets.filter(x=>names.includes(x.getAttribute('name')));
  const ambiguous=()=>Error('有多张工作表可能符合，请只保留目标工作表，或将目标表命名为“'+names[0]+'”');
  if(named.length>1)throw ambiguous();
  if(!named.length&&sheets.length!==1&&!matchHeader)throw Error('未找到指定表“'+names[0]+'”，请单独保存目标工作表');
  const relations=new Map(all(refs,'Relationship').map(x=>[x.getAttribute('Id'),x.getAttribute('Target')]));
  const strs=z.file('xl/sharedStrings.xml')?all(await read('xl/sharedStrings.xml'),'si').map(n=>n.textContent):[];
  let selected=null;
  for(const sheet of named.length?named:sheets){
   const title=sheet.getAttribute('name');
   const id=sheet.getAttributeNS('http://schemas.openxmlformats.org/officeDocument/2006/relationships','id');
   const file=relations.get(id);
   if(!file||!/^(?:\/xl\/)?worksheets\/[^/]+\.xml$/i.test(file))throw Error('工作表路径无效');
   const src=await read(file.startsWith('/')?file.slice(1):'xl/'+file);
   let issue='';
   const rows=all(src,'row').map(row=>{
    const arr=[];
    for(const c of all(row,'c')){
     const type=c.getAttribute('t'),ref=c.getAttribute('r')||'';
     const a=(ref.match(/^[A-Z]+/)||[''])[0];
     const j=a?[...a].reduce((n,c)=>n*26+c.charCodeAt(0)-64,0)-1:arr.length;
     const pos='工作表“'+title+'” '+(ref||('第 '+row.getAttribute('r')+' 行'))+' ';
     if(j>300){issue||=pos+'列数过多';continue}
     if(Object.hasOwn(arr,j))issue||=pos+'单元格重复';
     if(all(c,'f').length)issue||=pos+'包含公式。请复制后粘贴为值再导入';
     if(type==='e')issue||=pos+'包含错误值，请更正后导入';
     const v=all(c,'v')[0]?.textContent??'';
     if(type==='s'&&(!/^\d+$/.test(v)||Number(v)>=strs.length))issue||=pos+'文字索引无效';
     const value=type==='s'?strs[Number(v)]:type==='inlineStr'?all(c,'is')[0]?.textContent:v;
     if((value?.length||0)>8192)issue||=pos+'内容超过 8192 字符';
     arr[j]=value;
    }
    return arr;
   });
   if(!named.length&&sheets.length>1&&!rows.some(matchHeader))continue;
   if(selected)throw ambiguous();
   selected={rows,issue};
  }
  if(!selected)throw Error('未找到与“'+names[0]+'”表头匹配的工作表');
  if(selected.issue)throw Error(selected.issue);
  return selected.rows;
 }
 IO.readXlsx=readXlsx;
})(TableIO,typeof module==='undefined'?JSZip:require('jszip'));

if(typeof module!=='undefined')require('./legacy.js')(TableIO,require('./engine.js'));
if(typeof module!=='undefined')require('./oldxls.js')(TableIO);

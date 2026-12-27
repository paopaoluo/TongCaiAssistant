 // Classic 2.0 controls: project-specific libraries and recorded histories.
 const fitModes={observed:'法兰栏数量试算（手填副数优先）',explicit:'仅按手填连接副数计算'};
 const groupModes={strict:'严格分组（保留等级、DN 和备注）',visible:'样本六字段试算（允许跨等级）'};
 const editionLabel=()=>p.db.name||'自定义库';
 const localNotes={installed:'使用本机安装库，等级和规格按原表保留。',patched:'以修订表替换全部等级和同名规格表，其他规格沿用本机安装库。仅为试配。',patch:'仅使用独立修订表，缺失规格不会从安装库补齐。'};
 const demoNotes={installed:'空白自建库不含材料定义。可自行维护等级及规格，或在“项目选库与差异”中导入自有 DBF 库。',patched:'示例A展示法兰配套、快装密封和保冷计算。',patch:'示例B使用另一组虚构规格与每副用量，供换库对比。'};
 const pickDb=id=>lab('材料库',sel('edition',T.editions,id,'data-pick="edition"'),true);
 const fitPick=v=>lab('配套基数',sel('policy',fitModes,v||'explicit'),true);
 const groupPick=v=>lab('汇总方式',sel('groupMode',groupModes,v||'strict'),true);
 const warnNote=t=>`<div class="warning-box">${esc(t)}</div>`;
 const dbNote=id=>{
  if(!Object.hasOwn(T.editions,id))return note('当前工程保留自己的材料定义。');
  if(T.isPublicDemo)return note(demoNotes[id])+(id==='installed'?'':warnNote('示例库全部为虚构教学数据，不可用于工程选材或采购。'));
  return note(localNotes[id])+(id==='installed'?'':warnNote('修订表存在缺失引用。请核对等级、法兰规格和紧固件表名。'));
 };
 function editionPreview(){
  const id=V('edition',popup),target=T.edition(id),coverage=T.coverage(target);
  const changes=T.compareEditions(p.db,target,p.lines);
  const used=changes.filter(x=>x.uses&&x.state!=='定义相同');
  const body=changes.filter(x=>x.state!=='定义相同').sort((a,b)=>b.uses-a.uses);
  $('#dbSummary').innerHTML=dbNote(id)+note('目标库有 '+target.grades.length+' 个等级、'+coverage.pipe+' 张管表、'+coverage.bolt+' 张紧固件表。'+coverage.issues.length+' 项引用为空或缺表。')+
    (used.length?warnNote('本工程用到的 '+used.length+' 个等级有变化或缺失，涉及 '+used.map(x=>x.grade).join('、')+'。切换后须重新核实规格。'):'')+
    (body.length?showRecords(['等级','使用段数','变化','当前定义','目标定义','变化字段'],body.map(t=>[t.grade,t.uses,t.state,t.from,t.to,t.changed.join('、')])):note('两边的等级定义相同。管表及配套件仍按目标库完整替换。'));
 }
 async function editionsDialog(){
  await save();
  const id=p.db.id==='installed'?'patched':'installed';
  show('项目选库与差异',note('当前工程　'+p.name+'　/　'+editionLabel())+
   bar(B('pick-library','导入自有 DBF 库目录',pick('folder')),B('pick-library','选择多个库表',pick('files')),'只取材料定义，不带入旧工程')+
   `<div class="fields">${pickDb(id)}${lab('新副本名称',F('name',p.name.slice(0,62)+'（换库复核）'),true)}${fitPick(T.isPublicDemo?T.defaultPolicy:p.takeoff)}</div><div id="dbSummary"></div>`+
   note('换库另存为新工程。保留原始录入、手工附表、工况与阀门，重建全部规格库。新副本不沿用原分表和总表调整、系数、手工补项或自动计算附表，原工程不变。')+
   '<label><input type="checkbox" name="consent"> 已核对变化，确认只对新副本换库</label>','另存并换库',async v=>{
    if(!v.consent||!v.name.trim())throw Error('请确认变更范围并填写新项目名称');
    const doc=T.swapCopy(p,T.edition(v.edition),v.policy,v.name.trim());
    await createCopy(T.restore(JSON.stringify(doc)));go('grades');inform('已生成独立换库副本，请核实本工程等级定义');
   },true);
  editionPreview();$('select[name=edition]',popup).onchange=editionPreview;
 }
 function libReport(){
  const c=T.coverage(p.db);
  show('当前项目库核对',note(editionLabel()+'　'+p.db.grades.length+' 个等级，'+c.pipe+' 张管表，'+c.bolt+' 张紧固件表。按表名忽略大小写，未擅自修正源记录。')+
   (p.db.publicDemo?warnNote('当前工程使用虚构示例材料，请勿用于工程选材或采购。'):'')+
   (!p.db.grades.length?note('还没有管道等级。可编辑管件定义，或从“项目选库与差异”导入自有 DBF 库。'):c.issues.length?showRecords(['等级','引用字段','未匹配的表名'],c.issues):note('等级表中的外部表名均能定位，具体口径仍需按行核实。'))+
   c.suggestions.map((x,i)=>bar(B('accept-ref','核对 '+x.grade+' 缺失右括号',pick(i)),esc(x.to))).join('')+
   note('以下口径在同一管表中有多个规格。录入时可双击数量行，从“材料与配套”中选指定规格。')+
   (()=>{const all=new Map();for(const x of p.db.pipes){const key=x.表名+' | '+x.DN;if(!all.has(key))all.set(key,[]);all.get(key).push(T.normalize(x.壁厚))}
    const items=[...all.entries()].filter(z=>z[1].length>1);return items.length?showRecords(['表名及 DN','可选规格'],items.map(([k,v])=>[k,v.join('、')])):note('没有多规格口径。')})()+
   bar(B('cmd','项目选库与差异',pick('editions')),B('cmd','编辑管件定义',pick('grades'))),null,null,true);
 }
 function settingsDialog(){
  show('配套与汇总口径',`<div class="fields">${fitPick(p.takeoff)}${groupPick(p.grouping)}</div>`+
   note('手填连接副数优先，填 0 不带出配套。选择法兰栏试算时，未填副数会按法兰数量计算，请先确认单片和成副的计量口径。')+
   note('六字段模式按类别、名称、规格、材料或等级、单位和备注分组。不同管道等级可能合并，请核对汇总来源。')+
   warnNote('切换后会重新计算当前工程。原手填总表调整如果匹配不到，会标记待核。'), '应用',v=>change(()=>{p.takeoff=v.policy;p.grouping=v.groupMode}));
 }
 let importBag=null;
 function describeImport(){
  const k=V('stage',popup),b=importBag;if(!b||!k)return;
  const x=b.by[k];
  let s=note('将使用“'+x.title+'”作为唯一录入来源。共 '+x.segments+' 段、'+x.lines.length+' 条非标题记录，重复台账 '+x.duplicates+' 条。');
  if(x.invalid.length||x.orphans.length||b.notes.length)s+=warnNote('有未读表、无效管号或未知类别。'+[...x.invalid,...x.orphans,...b.notes].slice(0,4).join('。'));
  if(k==='final')s+=warnNote('最终表可能删去过螺栓和螺母。本版按连接条件重算配套，旧数据用于对账。');
  if(k==='draft')s+=note('空数量保持未确认，不能据空白补 1。');
  if(k==='tags'||k==='listing')s+=note('仅从当前选中的台账提取管号并建立空白底稿。');
  const id=V('edition',popup);
  s+=note('导入项目只创建副本，原文件不会被覆盖。配置基准为 '+T.editions[id]+(b.tables.管件定义表?'，可优先使用随工程的管件定义。':'。未找到旧管件定义，请核实选择。'));
  if(T.isPublicDemo)s+=id==='installed'?note('空白自建库不会补入任何示例材料。'):warnNote('所选基准含虚构示例材料，仅适合教学演示。');
  $('#import-summary').innerHTML=s;
 }
 function importPreview(batch){
  importBag=batch;
  const stages=Object.fromEntries(Object.entries(batch.by).map(([k,v])=>[k,v.title+'　'+v.segments+' 段 / '+v.lines.length+' 条']));
  const initial=Object.keys(stages)[0],oldItems=batch.tables.管件定义表;
  show('导入原版 DBF 工程 · 核对来源',`<div class="fields">${lab('新工程名称',F('name','原版材料复核'),true)}${lab('采用的数据阶段',sel('stage',stages,initial),true)}${pickDb('installed')}${fitPick(T.defaultPolicy)}</div>`+
   '<label><input type="checkbox" name="useTables" checked> 使用原工程可读定义和选用表，未附规格库从所选基准补足</label>'+
   '<label><input type="checkbox" name="conditions" checked> 同步原设备条件及隔热、防腐设定，仅保存参数，不自动加量</label>'+
   '<div id="import-summary"></div>'+note('识别到 '+batch.specs.size+' 张关联管表或紧固件表、'+(oldItems?.length||0)+' 条等级定义。临时表和其他批次不参与核量。')+
   note('旧分表的配套件只作对照。程序按本项目法兰行重算，不重复叠加。导入后请查看“旧表对账”。'),
   '导入为新工程',async v=>{
    if(!v.name.trim()||v.name.trim().length>80)throw Error('请填写不超过 80 个字的工程名称');
    const doc=IO.importBusiness(batch,{stage:v.stage,name:v.name.trim(),edition:v.edition,takeoff:v.policy,useTables:!!v.useTables,conditions:!!v.conditions});
    await createCopy(doc);importBag=null;go('archive');inform('原表只读导入完成，底稿、正式与最终分开核算');
   },true);
  describeImport();for(const n of ['edition','stage'])$('select[name="'+n+'"]',popup).onchange=describeImport;
 }
 function libraryPreview({db,notes}){
  const c=T.coverage(db),summary='等级 '+db.grades.length+' 个，管表 '+c.pipe+' 张（'+db.pipes.length+' 条），紧固件表 '+c.bolt+' 张（'+db.bolts.length+' 条），伴热对应 '+db.tracing.length+' 条。';
  show('导入自有材料库',note(summary)+
   '<div class="fields">'+lab('导入方式',sel('libMode',{empty:'使用此库建立空白工程',copy:'为当前工程另存换库副本'},'empty'),true)+
    lab('新工程名称',F('name','自有库工程'),true)+fitPick('explicit')+'</div>'+
   note('只读取管件定义、管子壁厚、紧固件和伴热对应表，不导入文件夹中的工程量。缺少的规格须另行补齐。')+
   note('如选择换库副本，保留当前工程的管段底稿、手工附表、工况和阀门，原工程不变。副本不沿用旧分表调整、系数或自动附表。')+
   (c.issues.length?warnNote('有 '+c.issues.length+' 个缺失引用，未用其他库补齐。')+showRecords(['等级','引用字段','表名'],c.issues):'')+
   (notes.length?note('已跳过 '+notes.length+' 个无法识别的文件。'+notes.slice(0,3).join('。')):''),
   '建立工程',async v=>{
    const name=v.name.trim();if(!name||name.length>80)throw Error('工程名称需为 1 至 80 字');
    const doc=v.libMode==='copy'?T.swapCopy(p,db,v.policy,name):T.newProject(name,'installed',v.policy);
    doc.db=T.copy(db);
    await createCopy(T.restore(T.projectText(doc)));go('grades');inform('材料库已导入新工程。请核对库表引用和口径。');
   },true);
 }
 function selectOld(folder,libraryOnly=false){
  const origin=$('#dlg');
  const el=document.createElement('input');el.type='file';el.multiple=true;el.accept='.dbf';
  if(folder)el.setAttribute('webkitdirectory','');
  el.onchange=async()=>{
   try{
    const selected=Array.from(el.files).filter(x=>!IO.skipName(x.name));
    const files=selected.filter(x=>!folder||x.webkitRelativePath.split('/').length===2);
    if(!files.length)throw Error('请选直接存放业务 DBF 的文件夹，或单独选择一个或多个 DBF 文件');
    if(files.length>700||files.reduce((s,f)=>s+f.size,0)>60000000)throw Error('只支持单个工程，DBF 总量请控制在 60 MB 内');
    const input=[];for(const f of files)input.push({name:f.name,bytes:await f.arrayBuffer()});
    if(!popup.open||$('#dlg')!==origin)return;
    if(libraryOnly)return libraryPreview(IO.readLibraryPack(input));
    const batch=IO.openBusiness(input);importPreview(batch);
   }catch(err){failure(err)}
  };el.click();
 }
 function legacyDialog(){
  show('导入原版 DBF 工程',note('选择直接包含管段材料表、正式材料表、最终材料表或管段表的文件夹。也可同时选择多张 DBF。')+
   bar(B('pick-dbf','选择 DBF 文件夹',pick('folder')),B('pick-dbf','选择多个 DBF',pick('files')))+
   note('下一步可预览各阶段的管段数，再选择其中一份创建独立工程。只读当前目录的业务数据，不执行其中的程序或脚本。')+
   warnNote('多个阶段的数量可能不同。旧总表、工作副本及临时表不会自动转为新用量。'));
 }
 function entryLocate(id,line){
  const l=p.lines.find(x=>x.id===line);if(!l)throw Error('本工程没有该管段');
  selected=l.id;rowId=l.items.find(x=>x.id===id)?.id||l.items[0]?.id||'';go('entry');scrollRow();
 }
 function tracePanel(l=current()||p.lines[0]){
  if(!l)return show('逐管追溯',note('还没有管段。请先从“连接CAD管道号”或“文件”导入数据。'));
  function paint(){
   const cur=p.lines.find(x=>x.id===V('traceId',popup))||l,frame=$('#traceBody');
   const gg=r.index.grade(cur.grade),stage=r.archive?.trace.get(cur.tag)||[];
   const picks=r.draft.filter(x=>x.lineId===cur.id),issues=r.byLine.get(cur.id)?.issues||[];
   const df=new Map(picks.map(x=>[x.id,x]));
   const texts={ok:'已计入',blank:'空白',zero:'明确为零',held:'待补',removed:'移除或调零'};
   const rows=cur.items.map(it=>{const x=T.resolve(cur,it,r.index),f=df.get(it.id);return [T.original(it.cat),it.sourceRow||'—',x.name||'未匹配',x.spec,x.dn,x.grade,it.qty===''?'空白':it.qty,texts[f?.status],x.ref]});
   const accepted=r.usable.filter(x=>x.lineId===cur.id);
   const sums=accepted.map(x=>{const t=r.sourceTotals.get(x.id+':'+x.cat);return [T.original(x.cat),x.name,x.spec,x.qty,x.unit,t?.qty,t?.adjusted,t?.sources.length,x.ref]});
   const html=note(cur.tag+'　'+(gg?.管子名称||'等级待补')+'　'+(gg?.管子材料||'')+'　'+(gg?.法兰类型||'')+' '+(gg?.PN||'')+'　'+(cur.start||'未填起点')+' → '+(cur.end||'未填终点'))+
    (issues.length?warnNote('本段有 '+issues.length+' 个检查事项。'+issues.slice(0,3).map(v=>v.msg).join('。')):'')+
    '<h3>管段录入</h3>'+showRecords(['类别','旧行','名称','规格','DN','等级','底稿量','状态','依据'],rows)+
    '<h3>本版分表和总表</h3>'+showRecords(['类别','名称','规格','分量','单位','全工程原量','计入量','来源数','依据'],sums)+note('同组总量只供追溯，不应按管段再次相加。')+
    (stage.length?'<h3>原表阶段</h3>'+showRecords(['类别','名称','DN','底稿','正式','最终','本版','原行号（底 / 正 / 终）','核对'],stage.map(x=>[T.original(x.cat),x.name,x.dn,x.draft,x.formal,x.final,x.now,x.rows,x.flag])):'')+
    bar(B('open-traced','返回此管段',pick(cur.id)));
   frame.innerHTML=html;
  }
  show('逐管追溯',bar(F('traceQuery','','筛选管号'),sel('traceId',Object.fromEntries(p.lines.map(x=>[x.id,x.tag])),l.id,'aria-label="追溯管段" class="grow"'))+'<div id="traceBody" class="trace-body"></div>',null,null,true);
  const box=$('[name=traceId]',popup);box.onchange=paint;
  $('[name=traceQuery]',popup).oninput=e=>{
   const q=T.code(e.target.value);
   box.innerHTML=options(Object.fromEntries(p.lines.filter(x=>x.tag.includes(q)).map(x=>[x.id,x.tag])),'');
   if(!box.options.length){$('#traceBody').innerHTML=note('没有符合条件的管号');return}
   paint();
  };paint();
 }

 function auditPage(){
  const archived=tab==='archive',held=tab==='pending',a=r.archive;
  const head=archived?['管号','类别','DN','等级','名称','旧底稿','旧正式','旧最终','本次分表','原行（底 / 正 / 终）','核对结果']:
   held?['管号或位号','类别','名称','等级','DN','原始量','单位','未计入原因']:
    ['管号','等级','DN','PN','法兰量','计量依据','基数','应配密封','表定栓','表定母','应配栓','应配母','状态','引用表及记录号','说明'];
  if(archived&&!a)return `<div class="stdpage"><div class="audit-head"><b>当前工程没有原版阶段记录</b>${note('先选旧工程的 DBF 文件夹。导入会另存，不改当前工程。')}${bar(B('cmd','导入原版 DBF 工程',pick('legacy')),B('end','返回工作区'))}</div></div>`;
  let arr=archived?[...a.trace.values()].flat():held?r.held:r.fits;
  if(archived&&kind==='diff')arr=arr.filter(x=>x.flag);
  if(!held&&!archived&&kind==='diff')arr=arr.filter(x=>x.state==='异常');
  renderedRows=arr;
  const cellsOf=x=>archived?[x.tag,T.original(x.cat),x.dn,x.grade,x.name,x.draft,x.formal,x.final,x.now,x.rows,x.flag]:
   held?[x.tag,T.categories[x.cat],x.name,x.grade,x.dn,x.qty,x.unit,x.hold]:
   [x.tag,x.grade,x.dn,x.pn,x.qty,x.auto?'法兰栏试算':'手填副数',x.basis??'待填',x.gasket,x.rateB,x.rateN,x.bolt,x.nut,x.state,x.table+(x.record?' #'+x.record:''),x.note];
  const widths=archived?[193,57,49,60,190,76,76,76,80,155,175]:held?[194,95,180,65,55,76,55,409]:
   [185,61,48,55,60,84,57,70,60,60,65,65,80,291,300];
  const intro=archived?`<b>重算来源　${esc(p.legacy.title)}</b>　原底稿与正式量不同 ${a.baseChanges.length} 行　原最终表缺正数量 ${a.missing.length} 行　端点不同 ${a.endpointConflicts} 段　代号不同 ${a.pressureConflicts} 段　旧总表可比直接项 ${a.sameTotals}/${a.totals.length} 相符`:
   held?`<b>${r.held.length} 行未进入汇总</b>　空白待确认 ${r.draft.filter(x=>x.status==='blank').length} 行　明确填 0 的 ${r.draft.filter(x=>x.status==='zero').length} 行`:
   `<b>当前计量　${esc(fitModes[p.takeoff||'explicit'])}</b>　${r.fits.length} 条法兰　${r.fits.filter(x=>x.state==='异常').length} 条异常　${p.hideDetailedBolts?'分表已隐藏紧固件，总表仍保留':'分表显示紧固件'}`;
  const desc=archived?'原行号按各自 DBF 物理顺序计。同管号、类别、等级和 DN 成组对照。分表量未乘系数，原空白改为零或正量均标记。分组多行请追溯。':
   held?'选中一条后点“定位并编辑”。无效数量与缺定义材料不会并入分表与总表。空白数量可在数据检查中逐项查看。':
   '按表定栓数与母数分别计算，螺柱的双母关系已包含在源表中。“吻合”只表示算术符合当前配置。';
  return `<div class="stdpage audit"><div class="audit-head">${intro}${note(desc)}</div>
   ${bar(F('filter',filterText,'管号、等级、类别、说明'),B('filter','查找'),B('reset-filter','全部'),
    held?'':B('only-diff',kind==='diff'?'显示全部':'仅看差异'),'<div class="grow"></div>',archived?B('archive-info','原表与差异明细'):B('cmd','配套与汇总口径',pick('policies')))}
   ${sheet(head,arr,{widths,rowHeight:23,cellsOf})}
   ${bar(B('audit-locate','定位并编辑'),B('audit-trace','追溯选中管段','aria-label="追溯选中管段"'),tab==='fits'?B('restore-fit','恢复本组配套'):'',B('cmd','核对清单',pick('issues')),B('cmd','导出核对底稿',pick('excel')),B('end','退出'))}</div>`;
 }
 function archivePanel(){
  const a=r.archive,L=p.legacy;
  show('原表与差异明细',note('重算以 '+L.title+' 为准。原表中没有对应材料时标为未见。复算量为系数及手工总表调整之前的分表合计。')+
   showRecords(['阶段','不同管号','非标题行'],Object.values(L.profiles).map(x=>[x.title,x.segments,x.count]))+
   note('正数量来自原正式表、原最终表未见')+
   showRecords(['管号','类别','旧正式','本次分表量','物理行号'],a.missing.map(x=>[x.tag,T.original(x.cat),x.formal,x.now,x.rows]))+
   note('原总表中的直接材料逐项比对。材料等级和备注按原表写法比较，附材不在此表。')+
   showRecords(['旧行','类别','名称','规格','原数量','本次原量','结果'],a.totals.map(x=>[x.row,T.original(x.cat),x.name,x.spec,x.qty,x.now??'未见',x.reason||(x.same?'吻合':'待核')]))+
   note('端点或压力管道代号有差异的管段。空白代号仅表示原记录未填，不能作为分类结论。')+
   showRecords(['管号','旧行','录入起点','录入终点','旧起点','旧终点','端点','候选','原代号','现值','代号'],r.legacyConditions.filter(row=>row[6]==='不同'||row[10]==='不同'))+
   (L.warnings.length?note('导入提示')+showRecords(['文件或行'],L.warnings.map(x=>[x])):'')+
   note('不同阶段的底稿数量、起终点可能不同。现有资料无法证明是删除、时序还是独立修改造成的。'),null,null,true);
 }
 function locateAudit(trace){
  const x=collectRecord(),l=p.lines.find(t=>t.id===x.lineId||t.tag===x.tag);
  if(!l){
   const m=p.extra.find(q=>q.id===x.id);if(m)return go(m.cat);
   if(p.manual?.some(q=>q.id===x.id))return go('total');
   throw Error('本工程已无对应管段');
  }
  if(trace)return tracePanel(l);
  const target=l.items.find(t=>t.id===x.id)||l.items.find(t=>(t.cat===x.cat||['GSK','BLT','NUT'].includes(x.cat)&&t.cat==='FFL')&&(!x.dn||(t.dn||l.dn)===x.dn));
  entryLocate(target?.id,l.id);if(activeRec())itemDialog();
 }
 function auxPreview(){
  const rows=p.auxAudit?.[tab]||[];
  if(!rows.length)return show('附表计算依据',note('暂无本版计算明细。请先从设置和原始工程量生成附表。'));
  const report=IO.schedules(p,r).find(t=>t.name===({PINS:'管道隔热复算',EINS:'设备隔热复算',COAT:'防腐复算'})[tab]);
  show('附表计算依据',note('依据最近一次初始化的几何和计量参数。手工补项只进本类明细表，不自动还原几何尺寸。')+
   showRecords(report.header,report.rows)+note('直管按实际外径计算。缺少管长的待确认行仅在复核时展示零长度。'),'导出复算表',()=>exportSheet(report),true);
 }
 function auditAction(a,id){
  if(a==='only-diff'){kind=kind==='diff'?'':'diff';recordPage=0;selectedIndex=0;filterText='';render();return}
  if(a==='accept-ref'){
   const x=T.coverage(p.db).suggestions[Number(id)];if(!x)throw Error('建议已失效，请重新核对');
   return ask('核对后更新本项目',x.grade+' 的紧固件表名“'+x.from+'”缺右括号。候选表“'+x.to+'”。仅更改本工程的引用，管材和标准请另外确认。','确认更新',()=>{
    change(()=>{const g=r.index.grade(x.grade);g[x.field]=x.to;g.记录号='项目'});inform('已修改项目引用，原库未变。可撤销本次修改。');
   });
  }
  if(a==='restore-fit'){
   const row=collectRecord();
   const count=['BLT','NUT','GSK'].filter(k=>p.formal?.[row.id+':'+k]).length;
   if(!count)throw Error('本组没有需恢复的分表配套调整。若总表有减量，请在总表恢复计算值。');
   return ask('恢复本组配套','对 '+row.tag+' 的此条法兰，清除 '+count+' 个垫片、螺栓或螺母分表调整。其他材料和总表调整保留。','重新配套',()=>change(()=>T.resetFit(p,row.id)));
  }
  if(a==='archive-info')return archivePanel();
  if(a==='audit-trace'||a==='audit-locate')return locateAudit(a==='audit-trace');
  if(a==='aux-audit')return auxPreview();
 }

 function updateMarkers(){
  const entries=entryById,states=new Map(r.draft.map(q=>[q.id,q])),warnings=new Set(r.fits.filter(x=>x.state==='异常').map(x=>x.id));
  for(const row of $$('.entry-grid tr[data-r]')){
   const x=states.get(row.dataset.r);if(!x)continue;
   const c=$('td.c-qty',row),item=entries.get(row.dataset.r);
   row.dataset.state=warnings.has(x.id)?'held':x.status;
   const message={zero:'明确为零，不进入汇总',blank:'空白待确认，数量未定',held:'待补，不进入汇总',removed:'分表中已删除',ok:'计入汇总'}[x.status];
   c.title=x.reason||message;
   const name=$('td.c-name input',row);if(name&&!name.value&&item)name.placeholder=T.categories[item.it.cat]+' · 待补名称';
   const field=$('input[data-field=joints]',row);
   if(field&&item)field.placeholder=p.takeoff==='observed'?'随法兰栏':'手填副数';
  }
 }

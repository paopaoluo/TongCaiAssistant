'use strict';
const test=require('node:test'),assert=require('node:assert/strict');
const fs=require('node:fs'),path=require('node:path'),os=require('node:os');
const {spawnSync}=require('node:child_process'),vm=require('node:vm');
const generator=require.resolve('../tools/demo-libraries.cjs');
const generate=cwd=>spawnSync(process.execPath,[generator],{cwd,encoding:'utf8',windowsHide:true});
function workspace(t){
 const base=path.resolve(os.tmpdir()),tmp=fs.mkdtempSync(path.join(base,'tc-profiles-'));
 t.after(()=>{
  if(path.dirname(tmp)!==base||!path.basename(tmp).startsWith('tc-profiles-'))throw Error('临时目录无效');
  fs.rmSync(tmp,{recursive:true,force:true});
 });
 return tmp;
}
function fixture(t){
 const tmp=workspace(t),run=generate(tmp);
 assert.equal(run.status,0,run.stderr);
 for(const file of ['web/engine.js','web/editions.js','release.json']){
  fs.copyFileSync(path.resolve(__dirname,'..',file),path.join(tmp,file));
 }
 const load=name=>JSON.parse(fs.readFileSync(path.join(tmp,'web',name+'.json'),'utf8'));
 return {T:require(path.join(tmp,'web/engine.js')),demo:{primary:load('installed'),revision:load('library')}};
}

// Fill both legacy schemas from synthetic rows. Tests never require a private snapshot.
function localPair(demo){
 const {primary,revision}=structuredClone(demo);
 delete primary.publicDemo;delete revision.publicDemo;
 revision.revision='20190923';revision.name='本机格式测试';
 function expand(key,rows,count){
  return Array.from({length:count},(_,i)=>{
   const r={...rows[i%rows.length],记录号:String(i+1)};
   if(key==='grades')r.管道等级=['L1B','L2E','L1E'][i]||'TEST'+i;
   else if(key==='tracing'){r.DN1=String(i+1);r.DN2=String(i+10)}
   else if(i>=rows.length)r.DN=String(i+100);
   return r;
  });
 }
 for(const [key,n] of Object.entries({grades:18,pipes:195,bolts:2468,tracing:22})){
  const [fields,data]=primary[key],rows=data.map(row=>Object.fromEntries(fields.map((k,i)=>[k,row[i]])));
  primary[key][1]=expand(key,rows,n).map(r=>fields.map(k=>r[k]));
 }
 for(const [key,n] of Object.entries({grades:23,pipes:24,bolts:258}))revision[key]=expand(key,revision[key],n);
 // One table has the same name in both inputs and must be replaced as a whole.
 const table=primary.bolts[1][0][primary.bolts[0].indexOf('表名')];
 for(const row of revision.bolts)row.表名=table;
 for(const row of revision.grades)if(row.螺栓螺母表!=='无')row.螺栓螺母表=table;
 return {primary,revision};
}

test('生成器预检两个目标，拒绝原库、损坏数据及链接，只更新明确标记的演示文件',t=>{
 const tmp=workspace(t),web=path.join(tmp,'web'),a=path.join(web,'installed.json'),b=path.join(web,'library.json');
 fs.mkdirSync(web);
 const read=file=>fs.readFileSync(file,'utf8');
 for(const content of ['{"source":"保留"}','{','{"publicDemo":"true"}','{"publicDemo":false}']){
  fs.writeFileSync(b,content);
  assert.notEqual(generate(tmp).status,0);
  assert.equal(read(b),content);assert(!fs.existsSync(a));
 }
 fs.writeFileSync(a,'{"private":true}');fs.writeFileSync(b,'{"publicDemo":true}');
 assert.notEqual(generate(tmp).status,0);
 assert.equal(read(a),'{"private":true}');assert.equal(read(b),'{"publicDemo":true}');
 fs.writeFileSync(a,'{"publicDemo":true}');
 const link=path.join(tmp,'same-file.json');fs.linkSync(b,link);
 assert.notEqual(generate(tmp).status,0);assert.equal(read(a),'{"publicDemo":true}');
 fs.unlinkSync(link);
 assert.equal(generate(tmp).status,0);
 const saved=[read(a),read(b)];
 for(const text of saved)assert.equal(JSON.parse(text).publicDemo,true);
 assert.equal(generate(tmp).status,0);assert.deepEqual([read(a),read(b)],saved);
});

test('公开版默认空库、手填副数，两个示例分离，五段二十行及配套、保冷可复算',t=>{
 const {T}=fixture(t),empty=T.newProject('测试');
 assert.equal(T.isPublicDemo,true);assert.equal(T.defaultPolicy,'explicit');
 assert.deepEqual(T.editions,{installed:'空白自建库',patched:'示例A',patch:'示例B'});
 assert.equal(empty.db.id,'installed');assert.equal(empty.takeoff,'explicit');
 for(const k of ['grades','pipes','bolts','tracing','gaskets'])assert.deepEqual(empty.db[k],[]);
 assert.deepEqual(T.restore(T.projectText(empty)),empty);
 for(const id of ['patched','patch']){
  const p=T.newProject('练习',id);
  assert.equal(p.takeoff,'explicit');assert.equal(p.db.publicDemo,true);
  assert.equal(T.coverage(p.db).issues.length,0);
  assert(p.db.grades.every(g=>['管子材料','法兰材料','垫片材料','弯头材料'].every(k=>g[k].includes('演示'))));
  assert(p.db.bolts.every(b=>['螺栓材料','螺母材料'].every(k=>b[k].includes('演示'))));
 }
 const p=T.demoV2(),r=T.build(p);
 assert.equal(p.sample,true);assert.equal(p.db.id,'patched');assert.equal(p.takeoff,'observed');
 assert.equal(p.lines.length,5);assert.equal(r.draft.length,20);
 assert.equal(p.lines[0].tag,'DEMO-A001-25-TC1-H');
 assert.deepEqual(p.lines.slice(0,2).map(l=>[l.items[1].qty,l.items[3].qty]),[['12.5','11'],['8.2','1']]);
 assert(!r.held.length);assert(!r.issues.some(x=>x.level==='error'));
 assert(r.usable.every(x=>x.material.includes('演示')));
 assert.equal(r.totals.find(x=>x.cat==='AGZ'&&x.grade==='TC1'&&x.dn==='25').qty,20.7);
 assert.deepEqual(r.fits.map(x=>[x.bolt,x.nut,x.gasket]),[[44,44,11],[4,4,1],[0,0,3]]);
 for(const cat of ['BLT','NUT'])assert.equal(r.totals.find(x=>x.cat===cat).qty,48);
 assert.equal(r.fits[2].table,'无');
 const aux=T.auxRows(p,'PINS');assert.deepEqual(aux.missing,[]);
 assert(aux.rows.some(x=>x.name.includes('演示保冷')&&x.tag===p.lines[3].tag));
 const original=T.projectText(p),q=T.swapCopy(p,T.edition('patch'),'observed');
 assert.equal(T.build(q).totals.find(x=>x.cat==='BLT').qty,72);
 assert.equal(T.projectText(p),original);
 assert.throws(()=>T.edition('constructor'));
});

test('公开与完整本机资料双向切换，工程快照、输入对象及取出的库彼此独立',t=>{
 const {T,demo}=fixture(t),local=localPair(demo);
 const before=T.demoV2(),old=T.project('旧版快照',T.edition('patch')),snapshots=[before,old].map(T.projectText);
 T.useCatalog(local);
 assert.equal(T.isPublicDemo,false);assert.equal(T.defaultPolicy,'observed');
 assert.equal(T.newProject('测试').takeoff,'observed');
 assert.equal(T.newProject('测试','patch').takeoff,'explicit');
 const db=T.edition('installed'),patched=T.edition('patched'),patch=T.edition('patch');
 assert.deepEqual([db.grades.length,db.pipes.length,db.bolts.length,db.tracing.length],[18,195,2468,22]);
 assert.deepEqual(patched.grades,patch.grades);assert.deepEqual(patched.bolts,patch.bolts);
 assert.equal(patched.pipes.length,db.pipes.length+patch.pipes.length);
 const localDoc=T.demoV2(),localText=T.projectText(localDoc);
 assert.equal(localDoc.db.id,'installed');assert.equal(T.build(localDoc).held.length,0);
 db.grades[0].管道等级='改动';local.primary.grades[1][0].fill('改动');local.revision.grades[0].管道等级='改动';
 assert.equal(T.edition('installed').grades[0].管道等级,'L1B');
 assert.equal(T.edition('patch').grades[0].管道等级,'L1B');
 assert.deepEqual([before,old].map(T.projectText),snapshots);
 for(const text of snapshots)assert.equal(T.projectText(T.restore(text)),text);
 T.useCatalog(demo);
 assert.equal(T.defaultPolicy,'explicit');assert.equal(T.isPublicDemo,true);
 assert.equal(T.newProject('空白').db.grades.length,0);
 assert.equal(T.projectText(localDoc),localText);assert.equal(T.projectText(T.restore(localText)),localText);
});

test('不完整、混搭、含非数据属性的输入均拒绝，失败时保留整套活动库',t=>{
 const {T,demo}=fixture(t),local=localPair(demo);
 let executed=false;
 const trap=()=>{executed=true;throw Error('不应访问')};
 const bad=[
  x=>{x.primary=local.primary},x=>{x.revision=local.revision},x=>{x.primary.publicDemo=false},
  x=>{x.primary.source='x'},x=>{x.primary.pipes[0][0]='__proto__'},x=>{x.primary.grades[1][0].pop()},
  x=>{x.primary.tracing[1][0][1]='0'},x=>{x.revision.bolts[0].螺母数量='-1'},
  x=>{x.primary.grades[1][0][x.primary.grades[0].indexOf('管子壁厚表')]='缺少引用'},
  x=>{x.revision.grades[0].管道等级=x.revision.grades[1].管道等级},
  x=>{x.revision.pipes[0].DN={toJSON:trap}},x=>{x.revision.grades[0].toJSON=trap},
  x=>{Object.defineProperty(x,'revision',{get:trap})},
  x=>{Object.defineProperty(x.primary.bolts[1][0],0,{get:trap})},
  x=>{Object.defineProperty(x.revision.pipes[0],'DN',{get:trap})}
 ];
 for(const change of bad){
  const input=structuredClone(demo);change(input);
  assert.throws(()=>T.useCatalog(input),/材料库/);
  assert.equal(T.isPublicDemo,true);assert.equal(T.edition('installed').grades.length,0);
 }
 assert.equal(executed,false);assert.throws(()=>T.useCatalog(null),/材料库/);
 T.useCatalog(local);
 const snapshot=Object.keys(T.editions).map(T.edition);
 local.revision.bolts.pop();
 assert.throws(()=>T.useCatalog(local),/材料库/);
 assert.equal(T.defaultPolicy,'observed');assert.deepEqual(Object.keys(T.editions).map(T.edition),snapshot);
});

test('切换后选库说明随当前模式更新，保留文件夹和多表两种 DBF 入口',async t=>{
 const {T,demo}=fixture(t),ctx={T,p:T.newProject('测试'),note:String,esc:String,lab:(_,v)=>v,sel:(k,m,v)=>k+'='+v,
  save:async()=>{},show:(_,html)=>{ctx.html=html},bar:(...a)=>a.join(''),F:()=>'',pick:String,B:(_,s)=>s,
  popup:{},V:()=>ctx.p.db.id==='installed'?'patched':'installed',$:()=>({}),showRecords:()=>''};
 const source=fs.readFileSync(path.resolve(__dirname,'../web/project-ui.js'),'utf8');
 vm.runInNewContext(source+'\nthis.describe=dbNote;',ctx);
 assert.match(ctx.describe('installed'),/空白自建库/);assert.match(ctx.describe('patched'),/虚构/);
 await ctx.editionsDialog();assert.match(ctx.html,/导入自有 DBF 库目录/);assert.match(ctx.html,/选择多个库表/);
 assert.match(ctx.html,/policy=explicit/);
 T.useCatalog(localPair(demo));ctx.p=T.newProject('测试');
 assert.match(ctx.describe('installed'),/本机安装库/);
 await ctx.editionsDialog();assert.match(ctx.html,/policy=observed/);
 T.useCatalog(demo);assert.match(ctx.describe('patch'),/示例B/);
});

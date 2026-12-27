'use strict';
// Standalone fixture writer. No installed data, project, engine or network input.
const fs=require('node:fs'),path=require('node:path'),{createHash}=require('node:crypto');

function teachingTables(series){
 const a=series==='A',grades=[],pipes=[],bolts=[];
 const label='演示'+series,pipe=label+'管径',fastener=label+'连接件';
 for(const [grade,kind] of [['TC1','循环'],['TC2','快装'],['TC3','支路']]){
  const quick=grade==='TC2',material=label+'材质-'+kind,standard=label+'规则-'+kind;
  grades.push({
   记录号:String(grades.length+1),管道等级:grade,
   管子名称:kind+'演示管',管子材料:material,管子标准号:standard,管子壁厚表:pipe,
   弯头名称:'演示弯头',弯头代号:'演示转角-'+series,弯头材料:material,弯头标准号:standard,
   法兰名称:quick?'演示快装接头':'演示连接法兰',法兰类型:quick?'演示快装':'演示盘',
   法兰系列号:'-'+series,法兰面:'演示面',PN:'演示压力-'+series,法兰材料:material,法兰标准号:standard,
   垫片名称:quick?'演示快装密封圈':'演示垫片',垫片材料:label+'密封材',垫片标准号:standard,
   螺栓螺母表:quick?'无':fastener
  });
 }
 // Deliberately fictitious dimensions, labels and quantities for arithmetic exercises.
 for(const [DN,diameter] of [['20','28.13'],['25','36.27'],['32','44.39']]){
  const 记录号=String(pipes.length+1),size=series+'-'+DN,count=a?'4':'6';
  pipes.push({记录号,表名:pipe,DN,壁厚:'Φ'+diameter+'×'+(a?'2.17':'2.31')});
  bolts.push({
   记录号,表名:fastener,DN,
   螺栓名称:'演示螺栓',螺栓规格:'演示栓-'+size,螺栓材料:label+'栓材',螺栓数量:count,
   螺栓等级:label+'栓级',螺栓标准:label+'栓规则',
   螺母名称:'演示螺母',螺母规格:'演示母-'+size,螺母材料:label+'母材',螺母数量:count,
   螺母等级:label+'母级',螺母标准:label+'母规则'
  });
 }
 return {grades,pipes,bolts};
}
function demoFiles(){
 const digest=rows=>createHash('sha256').update(JSON.stringify(rows)).digest('hex');
 const a={...teachingTables('A'),tracing:[{记录号:'1',DN1:'25',DN2:'43'},{记录号:'2',DN1:'32',DN2:'57'}]};
 const b={...teachingTables('B'),gaskets:[]};
 const primary={publicDemo:true,source:digest(a)};
 for(const [name,rows] of Object.entries(a)){
  const fields=Object.keys(rows[0]);
  primary[name]=[fields,rows.map(r=>fields.map(f=>r[f]))];
 }
 return {'installed.json':primary,'library.json':{publicDemo:true,name:'示例B',revision:'DEMO-B',...b,digest:digest(b)}};
}

function writeDemo(){
 const web=path.resolve('web');
 const dir=fs.lstatSync(web,{throwIfNoEntry:false});
 if(!dir)fs.mkdirSync(web);
 else if(!dir.isDirectory()||dir.isSymbolicLink())throw Error('web 必须是普通目录');
 const files=[],protectedFile=name=>Error('拒绝覆盖 '+name+'，仅可更新带 publicDemo:true 标记的独立演示文件。');
 // Complete the read-only preflight for both files before requesting write access.
 for(const [name,data] of Object.entries(demoFiles())){
  const dest=path.join(web,name),info=fs.lstatSync(dest,{throwIfNoEntry:false});
  const buffer=Buffer.from(JSON.stringify(data,null,2)+'\n');
  if(!info){files.push({name,dest,buffer});continue}
  if(!info.isFile()||info.nlink!==1)throw protectedFile(name);
  const content=fs.readFileSync(dest);
  let old;
  try{old=JSON.parse(content.toString('utf8'))}catch{throw protectedFile(name)}
  if(!old||!Object.hasOwn(old,'publicDemo')||old.publicDemo!==true)throw protectedFile(name);
  if(!content.equals(buffer))files.push({name,dest,buffer,info,content});
 }
 try{
  // Recheck the opened file itself. Never truncate a path on open.
  for(const file of files){
   const {name,dest,info,content}=file;
   if(!info)continue;
   file.fd=fs.openSync(dest,'r+');
   const opened=fs.fstatSync(file.fd);
   if(opened.dev!==info.dev||opened.ino!==info.ino||opened.nlink!==1||!content.equals(fs.readFileSync(file.fd)))throw protectedFile(name);
  }
  for(const file of files)if(file.fd===undefined)file.fd=fs.openSync(file.dest,'wx');
  for(const {fd,buffer} of files){
   let pos=0;
   while(pos<buffer.length){
    const written=fs.writeSync(fd,buffer,pos,buffer.length-pos,pos);
    if(!written)throw Error('演示文件写入未完成');
    pos+=written;
   }
   fs.ftruncateSync(fd,buffer.length);
  }
 }finally{
  for(const {fd} of files)if(fd!==undefined)fs.closeSync(fd);
 }
}
if(require.main===module){
 writeDemo();
 console.log('已生成公开教学材料库，全部数据为虚构演示。');
}

'use strict';
const {chromium}=require('playwright');
const fs=require('node:fs'),path=require('node:path'),url=require('node:url'),assert=require('node:assert/strict');
const T=require('../web/engine.js'),Zip=require('jszip');
const out=path.resolve('qa/public');fs.mkdirSync(out,{recursive:true});
const desktopChrome=process.env.TC_CHROME||'C:/Program Files/Google/Chrome/Application/chrome.exe';
(async()=>{
 const browser=await chromium.launch({headless:true,...(fs.existsSync(desktopChrome)?{executablePath:desktopChrome}:{}),args:['--disable-background-networking']});
 const view=await browser.newPage({locale:'zh-CN',acceptDownloads:true,viewport:{width:1344,height:856}});
 const errors=[],external=[],scenarios=[];
 const step=async(k,fn)=>{await fn();scenarios.push(k);assert.deepEqual(errors,[]);assert.deepEqual(external,[]);console.log('PASS',k)};
 view.on('pageerror',e=>errors.push(e.message));
 view.on('request',r=>{if(!/^(file|blob):/.test(r.url()))external.push(r.url().split(':')[0])});
 view.setDefaultTimeout(6500);
 const q=s=>view.locator(s),dlg=q('dialog[open]'),field=n=>dlg.locator('[name="'+n+'"]');
 const cmd=async id=>{const b=q('nav [data-id="'+id+'"]');await b.locator('xpath=../..').locator('.topMenu').click();await b.click()};
 const act=k=>q('main [data-a="'+k+'"]').first().click();
 const submit=async()=>{await dlg.locator('button[type=submit]').click();await dlg.waitFor({state:'hidden'})};
 const get=()=>view.evaluate(()=>JSON.parse(localStorage.getItem('tc.projects'))[localStorage.getItem('tc.current')]);
 const ready=()=>view.waitForFunction(()=>window.tcReady);
 try{
  await view.goto(url.pathToFileURL(path.resolve('build/index.html')).href);await ready();
  await step('纯演示数据可离线试用，13 个菜单、56 个入口均可定位',async()=>{
   assert(T.isPublicDemo);assert.equal(await q('.topMenu').count(),13);assert.equal(await q('nav .drop button').count(),56);
   assert.equal(await q('.entry-grid tr[data-r]').count(),20);
   assert((await q('.entry-grid tr.on .c-tag').innerText()).includes('TC1'));
   for(const b of await q('.topMenu').all()){await b.click();assert(await q('nav .drop:not([hidden])').count());await view.keyboard.press('Escape')}
   await view.screenshot({path:path.join(out,'workbench.png')});
  });
  await step('明细与总表合计，旧格式导出，Excel 不含公式或外链',async()=>{
   await cmd('fits');assert.equal(await q('.regular tr[data-index]').count(),3);
   await cmd('total');assert.match(await q('.regular').innerText(),/20\.7/);
   await cmd('excel');if(await field('allowDraft').count())await field('allowDraft').check();
   const download=view.waitForEvent('download');await submit();const wb=await download;
   const zip=await Zip.loadAsync(fs.readFileSync(await wb.path()),{checkCRC32:true});
   assert.equal(Object.keys(zip.files).filter(k=>/^xl\/worksheets\/sheet\d+\.xml$/.test(k)).length,16);
   const sheet=await zip.file('xl/worksheets/sheet1.xml').async('string');
   assert(sheet.includes('<v>20.7</v>')&&sheet.includes('<v>48</v>')&&!sheet.includes('<f>'));
   assert(!Object.keys(zip.files).some(s=>/externalLinks|vbaProject/.test(s)));
   await cmd('cad');await field('cadmode').selectOption('txt');if(await field('allowDraft').count())await field('allowDraft').check();
   const file=view.waitForEvent('download');await submit();assert.equal((await file).suggestedFilename(),'ZCL.TXT');
  });
  await step('新建不混用演示库，手填副数默认，缺项隔离，可从自有 DBF 另建库',async()=>{
   await cmd('new');assert.equal(await field('policy').inputValue(),'explicit');assert.equal(await field('edition').inputValue(),'installed');
   await field('name').fill('公共示范');await submit();
   assert.equal((await get()).db.grades.length,0);
   await cmd('import');await field('source').fill('TEST-X01-25-UNSET');await submit();await cmd('entry');
   await q('[data-field=qty]').nth(1).fill('9');await cmd('pending');assert.match(await q('.regular').innerText(),/UNSET/);
   await cmd('editions');assert.equal(await dlg.locator('[data-a=pick-library]').count(),2);await view.keyboard.press('Escape');
  });
  await step('336 行跨页双向键盘查找、复用单元格和工程重开',async()=>{
   const p=T.newProject('翻页回归','patched');
   T.insert(p,T.preview(p,Array.from({length:84},(_,n)=>'DEMO-'+String(n+1).padStart(3,'0')+'-25-TC1-H').join('\n')));
   for(const [n,line]of p.lines.entries())for(const it of line.items)it.qty=it.cat==='AGZ'?String(n+1):'0';
   await view.evaluate(p=>{localStorage.setItem('tc.projects',JSON.stringify({[p.id]:p}));localStorage.setItem('tc.current',p.id)},p);
   await view.reload();await ready();
   const col=()=>q('.entry-grid [data-field=qty]');
   await col().nth(149).fill('55.25');await col().nth(149).press('Enter');
   assert.match(await q('#position').innerText(),/151 \/ 336/);
   assert.equal(await col().nth(3).inputValue(),'39');
   await col().nth(3).fill('71.5');await q('.titlepages [data-id="-1"]').click();
   assert.equal(await col().nth(149).inputValue(),'55.25');
   assert.equal(await q('.entry-grid [data-field=joints]').count(),37);
   await view.keyboard.press('Control+f');await q('#quick-query').fill('DEMO-084');await view.keyboard.press('Enter');
   assert.equal(await col().count(),36);await q('#quick-query').fill('DEMO-010');await view.keyboard.press('Shift+Enter');
   const visible=await view.evaluate(()=>document.querySelector('.entry-grid tr.on').getBoundingClientRect().top>=document.querySelector('.entry-grid th').getBoundingClientRect().bottom-1);
   assert(visible);await cmd('save');await view.waitForFunction(()=>document.querySelector('#save').textContent.includes('已保存'));
   await view.reload();await ready();const doc=await get();
   assert.equal(doc.lines[37].items[1].qty,'55.25');assert.equal(doc.lines[38].items[1].qty,'71.5');
   assert.equal(doc.lines[39].items[1].qty,'40');
  });
  fs.writeFileSync(path.join(out,'flows.json'),JSON.stringify({scenarios,errors,external},null,2));
 }catch(e){await view.screenshot({path:path.join(out,'failed.png')});throw e}
 finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1});

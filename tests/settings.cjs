'use strict';
const assert=require('node:assert/strict');
const fs=require('node:fs'),path=require('node:path'),url=require('node:url');
const {chromium}=require('playwright');
const base=path.resolve('qa/v22'),input=url.pathToFileURL(path.resolve('build/index.html')).href;
fs.mkdirSync(base,{recursive:true});
(async()=>{
 const exe=process.env.TC_CHROME||'C:/Program Files/Google/Chrome/Application/chrome.exe';
 const browser=await chromium.launch({headless:true,...(fs.existsSync(exe)?{executablePath:exe}:{}),args:['--disable-background-networking']});
 const p=await browser.newPage({viewport:{width:1262,height:846},locale:'zh-CN'});
 const errors=[],requests=[],calls=[],done=[];
 const config={version:'2.2.0',installed:true,prefs:{autoUpdate:false,startup:false,density:'comfortable',appearance:'modern',lastCheck:''}};
 const release={available:true,canInstall:true,version:'2.10.0',notes:'演示更新\n调整表格滚动。'};
 let failure=false,updateFailure=false,loaded=null;
 p.setDefaultTimeout(5500);
 p.on('pageerror',e=>errors.push(e.message));p.on('request',r=>{if(!/^(file|blob):/.test(r.url()))requests.push(r.url().split(':')[0])});
 await p.addInitScript(()=>{
  const messages=[];
  Object.defineProperty(window.chrome,'webview',{value:{
   addEventListener:(k,fn)=>messages.push(fn),postMessage:msg=>window.bridge(msg).then(reply=>messages.forEach(f=>f({data:{request:msg.request,...reply}})))
  }});
 });
 await p.exposeFunction('bridge',async m=>{
  calls.push({op:m.op,key:m.key,auto:!!m.automatic});
  switch(m.op){
   case 'config':return {value:config};
   case 'load':return {value:loaded};
   case 'save':loaded=m.text;return {value:true};
   case 'memory':return {value:{bytes:172*1048576,host:50*1048576,complete:true,count:5}};
   case 'preference':
    if(failure)return {error:'测试写入失败'};
    config.prefs[m.key]=m.value;return {value:config.prefs};
   case 'checkUpdates':
    if(updateFailure)return {error:'模拟网络暂时不可用'};
    return {value:{release,ready:false,checkedAt:'2026-01-01T00:00:00Z'}};
   case 'downloadUpdate':return {value:{release,ready:true,checkedAt:'2026-01-01T00:00:00Z'}};
   case 'link':case 'cancelUpdate':case 'exit':case 'uninstall':return {value:true};
   default:return {error:'Unknown '+m.op};
  }
 });
 const q=s=>p.locator(s),button=k=>q('#preferences [data-pref="'+k+'"]').first(),choice=(k,v='')=>q('#preferences [data-option="'+k+'"]'+(v?'[data-value="'+v+'"]':''));
 const wait=s=>p.waitForFunction(s=>document.querySelector('#preferences').innerText.includes(s),s);
 const shot=name=>p.screenshot({path:path.join(base,name+'.png')});
 const step=async(title,body)=>{await body();assert.deepEqual(errors,[]);assert.deepEqual(requests,[]);done.push(title);console.log('PASS',title)};
 const ready=async()=>p.waitForFunction(()=>window.tcReady===true);
 const open=async()=>{await q('#tc-settings-button').click();await wait('172.0 MiB')};
 const action=k=>calls.filter(x=>x.op===k);
 try{
  await p.goto(input);await ready();await shot('workspace');
  await step('首次启动不查网，设置包含版本、工作集、社区、反馈及更新内容',async()=>{
   await open();assert.equal(await q('#app-version').innerText(),'2.2.0');
   assert.equal(await choice('autoUpdate').getAttribute('aria-checked'),'false');
   assert.deepEqual(action('checkUpdates'),[]);assert.deepEqual(action('downloadUpdate'),[]);
   assert.match(await q('#memory-detail').innerText(),/50\.0 MiB.*122\.0 MiB/);
   await q('[data-link=community]').click();await q('[data-link=feedback]').click();
   assert.deepEqual(action('link').map(x=>x.key),['community','feedback']);
   await button('log').click();assert((await q('.release-block li').count())>=4);await shot('changes');
   await button('about').click();await wait('172.0 MiB');await shot('about');
  });
  await step('确认前不卸载，按 Esc 收回确认，关闭时不影响工程',async()=>{
   await button('uninstall').click();assert.equal(await button('confirm-remove').count(),1);assert.equal(action('uninstall').length,0);
   await p.keyboard.press('Escape');assert(await q('#remove-confirm').isHidden());assert.equal(action('uninstall').length,0);
  });
  await step('关闭自动更新时，手查可见新版，未点下载不获取包，网络失败可重试',async()=>{
   updateFailure=true;await button('check').click();await wait('网络暂时不可用');
   updateFailure=false;await button('check').click();await wait('发现新版本 2.10.0');
   assert.equal(action('downloadUpdate').length,0);assert.equal(config.prefs.autoUpdate,false);
   await button('download').click();await wait('已通过校验');assert.equal(action('exit').length,0);
   await button('cancel-update').click();await wait('已取消本次更新');assert.equal(action('cancelUpdate').length,1);
  });
  await step('开机自启独立设置，写入失败不显示成功，关闭后重载仍关闭',async()=>{
   await button('general').click();await shot('general');assert.equal(await choice('startup').getAttribute('aria-checked'),'false');
   failure=true;await choice('startup').click();await wait('写入失败');assert.equal(await choice('startup').getAttribute('aria-checked'),'false');
   failure=false;await choice('startup').click();await p.waitForFunction(()=>document.querySelector('[data-option=startup]').ariaChecked==='true');
   assert(config.prefs.startup);await choice('startup').click();await p.waitForFunction(()=>document.querySelector('[data-option=startup]').ariaChecked==='false');
   await p.reload();await ready();assert.equal(config.prefs.startup,false);assert.equal(action('checkUpdates').length,2);
  });
  await step('主动启用自动更新才检查及暂存，关闭可取消，不主动退出',async()=>{
   await open();await choice('autoUpdate').click();await wait('已通过校验');assert.equal(action('downloadUpdate').at(-1).auto,true);
   assert.equal(action('exit').length,0);await choice('autoUpdate').click();await wait('已关闭自动更新');
   assert.equal(config.prefs.autoUpdate,false);assert.equal(await button('install').count(),0);
  });
  await step('保留录入位置，紧凑模式有效、可还原经典样式并收起工具栏',async()=>{
   await button('back').click();const cell=q('[data-field=qty]').nth(1);
   const measure=()=>cell.evaluate(e=>e.getBoundingClientRect().height);
   await cell.fill('18.875');const h=await measure();await p.keyboard.press('Control+,');await button('general').click();await choice('density','compact').click();
   await p.waitForFunction(()=>document.documentElement.dataset.density==='compact');await p.keyboard.press('Escape');
   assert((await measure())<h);assert.equal(await cell.inputValue(),'18.875');assert(await cell.evaluate(n=>n===document.activeElement));
   await open();await button('general').click();await choice('appearance','classic').click();
   await p.waitForFunction(()=>document.documentElement.dataset.appearance==='classic');await button('back').click();await shot('classic');
   await open();await button('general').click();await choice('appearance','modern').click();await choice('density','comfortable').click();await button('back').click();
   const height=()=>q('.entry-grid').evaluate(e=>e.clientHeight),before=await height();
   await q('[data-head=fold]').click();assert(await height()>before);await q('[data-head=fold]').click();
   await p.keyboard.press('Control+f');await q('#quick-query').fill('A002');await p.keyboard.press('Enter');
   assert.match(await q('.entry-grid .on .c-tag').innerText(),/A002/);
  });
  await step('五种尺寸下导航、状态栏和设置可操作，关闭设置保留数据',async()=>{
   for(const [width,height]of [[1060,630],[1366,660],[1262,846],[1536,920],[1920,1000]]){
    await p.setViewportSize({width,height});await open();
    for(const view of ['general','about','log']){
     await button(view).click();
     const bad=await p.evaluate(()=>Array.from(document.querySelectorAll('.pref-container,.pref-grid,.pref-main,.pref-row,.version-top,.pref-links,.pref-header,.pref-nav')).filter(x=>x.scrollWidth>x.clientWidth+2).map(x=>x.className));assert.deepEqual(bad,[]);
     if(width===1060&&view==='about')await shot('settings-small');
    }
    await button('back').click();assert.equal(await q('.topMenu').count(),13);
    const bad=await p.evaluate(()=>Array.from(document.querySelectorAll('.menus,.workspace-top,.winbar,.status,.entry-layout,.op,.quick,.edit-bottom')).filter(x=>x.scrollWidth>x.clientWidth+3).map(x=>[x.className,x.scrollWidth,x.clientWidth]));assert.deepEqual(bad,[]);
    if(width===1060)await shot('small');
   }
   assert.equal(await q('[data-field=qty]').nth(1).inputValue(),'18.875');
  });
  fs.writeFileSync(path.join(base,'settings.json'),JSON.stringify({done,errors,requests},null,2));
 }catch(e){await shot('issue');throw e}
 finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1});

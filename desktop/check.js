(async()=>{
 const result={ok:false};
 const click=s=>{const e=document.querySelector(s);if(!e)throw Error("找不到 "+s);e.click()};
 const wait=async fn=>{for(let n=0;n<120;n++){if(fn())return;await new Promise(r=>setTimeout(r,40))}throw Error("窗口响应超时 "+document.getElementById('tips')?.textContent)};
 try{
  click('#tc-settings-button');
  await wait(()=>document.querySelector('#memory-total')?.innerText.includes('MiB'));
  result.settings={
   version:document.querySelector('#app-version').textContent,
   auto:document.querySelector('[data-option=autoUpdate]').getAttribute('aria-checked'),
   memory:document.querySelector('#memory-total').textContent,
   detail:document.querySelector('#memory-detail').textContent,
   links:Array.from(document.querySelectorAll('[data-link]'),b=>b.dataset.link)
  };
  click('#preferences [data-pref=general]');
  result.settings.startup=document.querySelector('[data-option=startup]').getAttribute('aria-checked');
  click('#preferences [data-pref=back]');
  if(result.settings.auto!=='false'||result.settings.startup!=='false')throw Error('默认开关状态错误');
  click('nav [data-id=demo]');
  await wait(()=>document.querySelector('.entry-grid tr[data-r]:nth-child(2) input[data-field=qty]')?.value==='12.5');
  const first=document.querySelector('.entry-grid tr[data-r]:nth-child(2) input[data-field=qty]');
  result.initial=first.value;
  click('nav [data-id=save]');await wait(()=>document.querySelector('#save')?.innerText.includes('已保存'));
  first.value='13.125';first.dispatchEvent(new Event('input',{bubbles:true}));first.dispatchEvent(new Event('change',{bubbles:true}));
  click('nav [data-id=save]');
  await wait(()=>document.querySelector('#save')?.innerText.includes('已保存'));
  click('nav [data-id=open]');await wait(()=>document.querySelector('dialog[open] input[name=choose]'));
  result.projects=document.querySelectorAll('input[name=choose]').length;
  click('dialog button[type=submit]');await wait(()=>!document.querySelector('dialog[open]'));
  result.reload=document.querySelector('.entry-grid tr[data-r]:nth-child(2) input[data-field=qty]').value;
  if(result.reload!=='13.125')throw Error('工程回读值不符');
  click('nav [data-id=open]');await wait(()=>document.querySelector('dialog[open] input[name=previous]'));
  const original=document.querySelector('dialog input[name=choose]:checked').value;
  click('dialog input[name=previous]');click('dialog button[type=submit]');await wait(()=>!document.querySelector('dialog[open]'));
  result.previous=document.querySelector('.entry-grid tr[data-r]:nth-child(2) input[data-field=qty]').value;
  if(result.previous!=='12.5'||!document.title.includes('上版恢复'))throw Error('恢复上一存档失败');
  click('nav [data-id=open]');await wait(()=>document.querySelector('dialog[open] input[name=choose]'));
  result.recoveredCount=document.querySelectorAll('input[name=choose]').length;
  click('dialog input[value="'+original+'"]');click('dialog button[type=submit]');await wait(()=>!document.querySelector('dialog[open]'));
  if(document.querySelector('.entry-grid tr[data-r]:nth-child(2) input[data-field=qty]').value!=='13.125'||result.recoveredCount!==result.projects+1)throw Error('未保留原工程');
  result.preserved=true;
  for(const k of ['excel','cad','text']){
   click('nav [data-id='+k+']');await wait(()=>document.querySelector('dialog[open] button[type=submit]'));
   click('dialog button[type=submit]');await wait(()=>!document.querySelector('dialog[open]'));
  }
  await wait(()=>/已保存|已从本地打开/.test(document.querySelector('#save').innerText));
  for(const code of ['n0','n1']){
   click('nav [data-id=cad]');await wait(()=>document.querySelector('dialog[open] select[name=cadmode]'));
   document.querySelector('dialog select[name=cadmode]').value='txt';document.querySelector('dialog select[name=sheet]').value=code;
   click('dialog button[type=submit]');await wait(()=>!document.querySelector('dialog[open]'));
  }
  const any=s=>document.querySelector(s);
  const fire=(e,k)=>e.dispatchEvent(new Event(k,{bubbles:true}));
  click('nav [data-id=open]');await wait(()=>any('dialog[open] input[name=choose]'));
  const preset=Array.from(document.querySelectorAll('dialog .projects label')).find(e=>e.textContent.includes('验收-原表重算'));
  if(preset){
   preset.querySelector('input').checked=true;
   click('dialog button[type=submit]');await wait(()=>!any('dialog[open]'));
   await wait(()=>document.title.includes('验收-原表重算'));
   click('nav [data-id=archive]');await wait(()=>any('.audit-head'));
   result.archive=any('.audit-head').innerText;
   if(!result.archive.includes('8/8'))throw Error('原总表未对齐');
   click('nav [data-id=excel]');await wait(()=>any('dialog[open] select[name=sheet]'));
   if(any('input[name=allowDraft]'))any('input[name=allowDraft]').checked=true;
   click('dialog button[type=submit]');await wait(()=>!any('dialog[open]'));
   for(const key of ['n0','n1','n2','n3','n4']){
    click('nav [data-id=cad]');await wait(()=>any('dialog[open] select[name=cadmode]'));
    const sh=any('dialog select[name=sheet]');sh.value=key;fire(sh,'change');
    const mode=any('dialog select[name=cadmode]');mode.value='txt';fire(mode,'change');
    if(any('input[name=allowDraft]'))any('input[name=allowDraft]').checked=true;
    click('dialog button[type=submit]');await wait(()=>!any('dialog[open]'));
   }
   click('nav [data-id=archive]');
  }else click('dialog [data-a=dismiss]');
  result.ok=true;
 }catch(e){result.error=e.message;result.stack=e.stack}
 window.verifyResult=result;
})();

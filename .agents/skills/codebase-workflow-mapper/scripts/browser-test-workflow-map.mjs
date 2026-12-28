import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL, fileURLToPath } from 'node:url';
import { createRequire } from 'node:module';
const require=createRequire(import.meta.url);
const { chromium }=require('playwright');
const htmlPath=path.resolve(process.argv[2]||''); if(!fs.existsSync(htmlPath))throw new Error('HTML file not found');
const chrome='C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe';
const browser=await chromium.launch({headless:true,executablePath:fs.existsSync(chrome)?chrome:undefined});
for(const width of [1024,736,390]){
  const page=await browser.newPage({viewport:{width,height:900}});const errors=[];page.on('pageerror',e=>errors.push(e.message));
  await page.goto(pathToFileURL(htmlPath).href);await page.waitForTimeout(100);
  const result=await page.evaluate(()=>{const root=document.querySelector('#papermark-source-map');const tracks=[...root.querySelectorAll('.track')];const overflow=document.documentElement.scrollWidth>document.documentElement.clientWidth;const oneRow=tracks.every(t=>{const ys=[...t.querySelectorAll('.station')].map(x=>Math.round(x.getBoundingClientRect().top));return new Set(ys).size===1;});return{workflowCount:root.querySelectorAll('.workflow').length,openTrays:root.querySelectorAll('.workflow[data-open="true"] .tray').length,overflow,oneRow};});
  await page.click('[data-view="graph"]');const graphVisible=await page.locator('#dep-graph').evaluate(e=>getComputedStyle(e).display!=='none');
  await page.click('[data-page-button="dependencies"]');const inventoryVisible=await page.locator('[data-page="dependencies"]').evaluate(e=>!e.hidden&&getComputedStyle(e).display!=='none');
  const inventoryState=await page.evaluate(()=>({symbols:document.querySelectorAll('#symbol-list .symbol-item').length,hasDetail:Boolean(document.querySelector('#symbol-detail h2')),overflow:document.documentElement.scrollWidth>document.documentElement.clientWidth}));
  if(errors.length||result.overflow||result.openTrays!==1||!graphVisible||!inventoryVisible||inventoryState.overflow||(inventoryState.symbols>0&&!inventoryState.hasDetail)||(width>=736&&!result.oneRow))throw new Error(`${width}px failed: ${JSON.stringify({errors,result,graphVisible,inventoryVisible,inventoryState})}`);
  console.log(`ok ${width}px: ${JSON.stringify({...result,inventorySymbols:inventoryState.symbols})}`);await page.close();
}
await browser.close();

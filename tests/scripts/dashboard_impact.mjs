// Isolated Chrome profile and a private DevTools pipe. No network debugging port.
import {spawn} from "node:child_process";
import {readFileSync, writeFileSync} from "node:fs";
import assert from "node:assert/strict";
import {setTimeout as delay} from "node:timers/promises";
const {port,token,home}=JSON.parse(readFileSync(0,"utf8"));
const chrome=spawn("/usr/bin/google-chrome",["--headless","--disable-background-networking","--no-first-run",
  "--disable-sync","--remote-debugging-pipe","--user-data-dir="+home+"/chrome","about:blank"],
  {env:{...process.env,PATH:"/usr/bin:/bin"},stdio:["ignore","ignore","ignore","pipe","pipe"]});
let id=0, buf="", sessionId;
const pending=new Map();
chrome.stdio[4].setEncoding("utf8").on("data",chunk=>{
  buf+=chunk;
  while (buf.includes("\0")) {
    const end=buf.indexOf("\0"), msg=JSON.parse(buf.slice(0,end));
    buf=buf.slice(end+1);
    if (pending.has(msg.id)) {
      pending.get(msg.id)(msg);
      pending.delete(msg.id);
    }
  }
});
function send(method,params={}) {
  return new Promise((resolve,reject)=>{
    const timeout=setTimeout(()=>reject(new Error("Timeout "+method)),20000);
    pending.set(++id,msg=>{
      clearTimeout(timeout);
      if (msg.error) reject(new Error(method)); else resolve(msg.result);
    });
    chrome.stdio[3].write(JSON.stringify({id,method,params,sessionId})+"\0");
  });
}
async function evaluate(expression) {
  const result=await send("Runtime.evaluate",{expression,returnByValue:true});
  if (result.exceptionDetails) throw new Error("Page evaluation failed");
  return result.result.value;
}
async function waitFor(expression) {
  for (let i=0;i<80;i++) {
    if (await evaluate(expression)) return;
    await delay(80);
  }
  throw new Error("Dashboard state timed out: "+expression.split(".")[0]);
}
try {
  const {targetId}=await send("Target.createTarget",{url:"about:blank"});
  ({sessionId}=await send("Target.attachToTarget",{targetId,flatten:true}));
  await send("Emulation.setDeviceMetricsOverride",{width:360,height:720,deviceScaleFactor:1,mobile:false});
  await send("Page.navigate",{url:"http://127.0.0.1:"+port+"/"});
  await waitFor("document.readyState==='complete' && document.getElementById('key')");
  await evaluate("document.getElementById('key').value="+JSON.stringify(token)+";document.querySelector('form').requestSubmit()");
  await waitFor("document.querySelector('#report-age')!==null");
  const content="document.getElementById('content').innerText";
  const text=await evaluate(content);
  for (const expected of ["2026-03-01 bis 2026-03-30 (UTC)", "Alter beim Abruf 2 h",
                          "pi · Klasse aaaaaaaaaaaa · 5 Aufgaben", "negativen Merkmalen: 1"]) {
    assert(text.includes(expected),expected);
  }
  assert.deepEqual(await evaluate(`Array.from(document.querySelectorAll("tbody"),body=>
    Array.from(body.rows,row=>Array.from(row.cells,cell=>cell.textContent)))`),[
    [
      ["Erste Prüfung bestanden","50 %","2 / 4","1"],
      ["Belegte Änderung","100 %","1 / 1","4"],
      ["Rückfall in 7 Tagen","0 %","0 / 1","1"],
      ["Unabhängig geprüft","50 %","1 / 2","0"],
      ["Schädlich","100 %","1 / 1","0"],
      ["Irreführend","100 %","1 / 1","0"],
      ["Unnötig","0 %","0 / 1","0"]
    ],
    [
      ["Weitere Versuche Ø","1","1","4"],
      ["Reparatur in Minuten · Median","3","2","0"],
      ["Tokens ein / aus","0 / 0","1","4"]
    ],
    [["codex","-10","13"],["codex","0","0"],["codex","10","-10"]]
  ]);
  await evaluate("document.getElementById('nav-impact').focus()");
  for (let i=0;i<3;i++) {
    for (const type of ["keyDown","keyUp"]) await send("Input.dispatchKeyEvent",{
      type,key:"Tab",code:"Tab",windowsVirtualKeyCode:9
    });
    assert(await evaluate(`document.activeElement===document.querySelectorAll("#content [role=region]")[${i}]`));
  }
  const file=home+"/access.json";
  writeFileSync(file,JSON.stringify({...JSON.parse(readFileSync(file)),views:[]}));
  await evaluate("document.getElementById('refresh').click()");
  await waitFor("document.querySelector('#nav-impact')===null");
  assert.equal(await evaluate(content),"");
  console.log("Chrome: impact report, keyboard tables and withdrawal passed");
} finally {
  chrome.kill();
  if (chrome.exitCode===null) await Promise.race([new Promise(done=>chrome.once("exit",done)),delay(1500)]);
}

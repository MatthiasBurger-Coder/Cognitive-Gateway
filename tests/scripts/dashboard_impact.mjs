import {readFileSync, writeFileSync} from "node:fs";
import assert from "node:assert/strict";

export async function checkImpact({home, evaluate, waitFor, send}) {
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
}

// Private DevTools pipe for an isolated Chrome process.
export function chromePipe(chrome,currentSession,intercept) {
  let id=0, buf="";
  const pending=new Map();
  chrome.stdio[4].setEncoding("utf8").on("data",chunk=>{
    buf+=chunk;
    while (buf.includes("\0")) {
      const end=buf.indexOf("\0"), msg=JSON.parse(buf.slice(0,end));
      buf=buf.slice(end+1);
      if (msg.method==="Fetch.requestPaused" && intercept) void intercept(msg.params);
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
      chrome.stdio[3].write(JSON.stringify({id,method,params,sessionId:currentSession()})+"\0");
    });
  }
  async function evaluate(expression) {
    const result=await send("Runtime.evaluate",{expression,returnByValue:true});
    if (result.exceptionDetails) throw new Error("Page evaluation failed");
    return result.result.value;
  }
  return {send,evaluate};
}

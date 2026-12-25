// Offline local-WebUI target selection regression. No HTTP, SSH, or browser needed.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const profile = (host, fingerprint) =>
  ({host, username:"lab",port:22,fingerprint});
const build=profile("192.0.2.1","SHA256:"+"A".repeat(43));
const deploy=profile("192.0.2.2","SHA256:"+"B".repeat(43));
const html=fs.readFileSync(path.join(__dirname,"../webui/local.html"),"utf8");
const script=html.split("<script>")[1].split("</script>")[0]
  .replace("__TOKEN__","test").replace("__TARGET__",JSON.stringify({build,deploy}));
const elements={};
const id=name=>elements[name]??(elements[name]={value:"",checked:false,textContent:"",disabled:false});
id("action").value="check";
let sent;
let posts=0;
let stale=false;
let refreshed=false;
const mockFetch=async (url, options)=>{
  if(options.method==="POST"){
    posts++;
    sent=JSON.parse(options.body);
    return stale?{status:409,ok:false,json:async()=>({error:"Target changed; refresh and review it"})}
      :{status:202,ok:true,json:async()=>({state:"running"})};
  }
  return {ok:true,json:async()=>({state:"idle"})};
};
let copied, clipboardFails=false;
const context=vm.createContext({
  navigator:{clipboard:{writeText:async text=>{if(clipboardFails)throw Error("denied");copied=text}}},
  setTimeout(){},
  document:{getElementById:id},fetch:mockFetch,setInterval(){},
  location:{reload(){refreshed=true;}},
});
(async()=>{
  vm.runInContext(script,context);
  await new Promise(resolve=>setImmediate(resolve));
  assert.match(id("target").textContent,/Deploy: lab@192\.0\.2\.2:22/);
  id("confirm").checked=true;id("sudo").value="synthetic";
  id("action").value="build-linux";id("action").onchange();
  assert.match(id("target").textContent,/Build: lab@192\.0\.2\.1:22/);
  assert.equal(id("fingerprint").textContent,build.fingerprint);
  assert.equal(id("confirm").checked,false);assert.equal(id("sudo").value,"");
  id("confirm").checked=true;await id("start").onclick();
  assert.deepEqual(sent.reviewed_target,build);
  assert.equal(sent.action,"build-linux");assert.equal(sent.confirm,true);
  assert.equal(id("confirm").checked,false);
  await vm.runInContext("status()",context);
  id("action").value="deploy";id("action").onchange();
  assert.equal(id("fingerprint").textContent,deploy.fingerprint);
  id("confirm").checked=true;stale=true;await id("start").onclick();
  assert.deepEqual(sent.reviewed_target,deploy);
  assert.equal(id("start").disabled,true);
  assert.match(id("fingerprint").textContent,/Profile changed/);
  await vm.runInContext("status()",context);
  assert.equal(id("start").disabled,true);
  await id("start").onclick();assert.equal(posts,2);
  id("refresh").onclick();assert.equal(refreshed,true);
  // Copy puts exactly the shown output on the clipboard, and says when it cannot.
  id("output").textContent="line one\nline two";
  await id("copy").onclick();
  assert.equal(copied,"line one\nline two");assert.equal(id("copy").textContent,"Copied");
  clipboardFails=true;await id("copy").onclick();
  assert.equal(id("copy").textContent,"Copy failed");
  console.log("PASS: displayed build/deploy profiles, consent reset, submitted snapshot, stale-target refusal UI");
})().catch(e=>{console.error(e);process.exitCode=1;});

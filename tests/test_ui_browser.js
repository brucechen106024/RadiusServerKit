// Actual Chromium regression of the shared frontend with mocked HTTP APIs.
// Dev-only: Node + Playwright + Chromium. No real SSH, sudo or remote deployment.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const http = require("node:http");
const { chromium } = require("playwright");
const dir = path.resolve(__dirname, "../webui");
const file = name => fs.readFileSync(path.join(dir, name), "utf8");
const profile = (host, letter) => ({host, username:"lab",port:22,fingerprint:"SHA256:"+letter.repeat(43)});
const build = profile("192.0.2.1","A"), deploy = profile("192.0.2.2","B");
const operations = [
    {action:"check",role:"deploy",confirmation:false,privileged:false},
    {action:"build-linux",role:"build",confirmation:true,privileged:false},
    {action:"deploy",role:"deploy",confirmation:true,privileged:true},
    {action:"status",role:"deploy",confirmation:false,privileged:false},
];
const config = {mode:"controller",version:"fixture",token:"test-token",profiles:{build,deploy},operations};
function render(cfg) {
    return file("index.html").replace("__RSK_STYLE__",file("styles.css"))
        .replace("__RSK_SCRIPT__",file("app.js")).replace("__RSK_CONFIG__",JSON.stringify(cfg).replaceAll("<","\\u003c"));
}
let mode = "controller", job = {state:"idle"}, stale = false, posts = [], requests = [], serverBad = false;
const server = http.createServer(async (req,res) => {
    requests.push([req.method,req.url]);
    const reply = (status,payload,type="application/json") => {
        res.writeHead(status,{"Content-Type":type,"Cache-Control":"no-store"});
        res.end(type === "application/json" ? JSON.stringify(payload) : payload);
    };
    if (req.url === "/") return reply(200,render(mode==="controller"?config:{mode:"server",version:"fixture"}),"text/html");
    if (mode==="controller" && req.url==="/api/job") {
        assert.equal(req.headers["x-rsk-token"],config.token);
        if (req.method==="GET") return reply(200,job);
        if (req.method==="POST") {
            const parts=[];
            for await (const chunk of req) parts.push(chunk);
            const data=JSON.parse(Buffer.concat(parts));
            posts.push(data);
            if(stale)return reply(409,{error:"Target changed; refresh and review it"});
            job={state:"running"};
            return reply(202,job);
        }
    }
    if (mode==="server" && req.method==="GET") {
        if(req.url==="/api/status") return serverBad?reply(503,{}):reply(200,{version:"fixture",mode:"Authenticated HTTPS tunnel",services:{"rsk-radius":"active",mariadb:"inactive"},capabilities:{tools:{hostapd:true,eapoltest:false}},limitations:["Read-only"]});
        if(req.url==="/api/reports") return reply(200,[{run_id:"0123456789ab",mode:"wired",status:"PASS",cases:[{name:"fixture",detail:"<img src=x onerror=alert(1)>"}]}]);
    }
    return reply(404,{error:"not found"});
});
(async()=>{
    await new Promise(resolve=>server.listen(0,"127.0.0.1",resolve));
    const browser = await chromium.launch({headless:true,...(process.env.CHROMIUM ? {executablePath:process.env.CHROMIUM} : {})});
    try {
        const page=await browser.newPage({viewport:{width:1280,height:900}});
        const errors=[];
        page.on("pageerror",e=>errors.push(e.message));
        const url="http://127.0.0.1:"+server.address().port;
        await page.goto(url);
        const loc=id=>page.locator("#"+id);
        await page.waitForFunction(()=>!document.getElementById("start").disabled);
        assert.match(await loc("target").textContent(), /lab@192\.0\.2\.2:22/);
        assert.equal(await loc("sudo").isDisabled(),true);
        await loc("action").selectOption("build-linux");
        assert.match(await loc("target").textContent(), /lab@192\.0\.2\.1:22/);
        assert.equal(await loc("fingerprint").textContent(),build.fingerprint);
        assert.equal(await loc("start").isDisabled(),true);
        await loc("confirm").check();
        await loc("start").click();
        await page.waitForFunction(()=>document.getElementById("state").textContent==="running");
        assert.deepEqual(posts[0].reviewed_target,build);
        assert.equal(posts[0].sudo_password,"");
        assert.equal(await loc("action").isDisabled(),true);
        job={state:"done",result:{exit_code:0,stdout:"fixture",stderr:""}};
        await page.waitForFunction(()=>!document.getElementById("action").disabled);
        await loc("action").selectOption("deploy");
        await loc("sudo").fill("synthetic");
        await loc("confirm").check();
        await loc("action").selectOption("status");
        assert.equal(await loc("sudo").inputValue(),"");
        assert.equal(await loc("confirm").isChecked(),false);
        await loc("action").selectOption("deploy");
        await loc("sudo").fill("synthetic");
        await loc("confirm").check();
        stale=true;
        await loc("start").click();
        await page.waitForFunction(()=>document.getElementById("fingerprint").textContent.includes("Profile changed"));
        assert.deepEqual(posts[1].reviewed_target,deploy);
        assert.equal(posts[1].sudo_password,"synthetic");
        assert.equal(await loc("sudo").inputValue(),"");
        assert.equal(await loc("confirm").isChecked(),false);
        assert.equal(await loc("start").isDisabled(),true);
        assert.equal(posts.length,2);
        assert.equal(await page.evaluate(()=>JSON.stringify(localStorage)+JSON.stringify(sessionStorage)),"{}{}");
        await loc("refresh").click();
        await page.waitForFunction(()=>!document.getElementById("start").disabled);
        await page.setViewportSize({width:375,height:812});
        assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),true);
        if(process.env.RSK_SCREENSHOT_DIR)await page.screenshot({path:path.join(process.env.RSK_SCREENSHOT_DIR,"controller.png"),fullPage:true});
        mode="server";requests=[];
        await page.goto(url);
        await page.waitForFunction(()=>document.getElementById("services").textContent.includes("rsk-radius"));
        assert.equal(await loc("start").count(),0);
        assert.equal(await loc("sudo").count(),0);
        assert.equal(await loc("runs").locator("a").getAttribute("href"),"/api/report/0123456789ab");
        assert.equal(await loc("detail").locator("img").count(),0);
        assert.equal(await page.evaluate(()=>JSON.parse(document.getElementById("rsk-config").textContent).token),undefined);
        assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),true);
        if(process.env.RSK_SCREENSHOT_DIR)await page.screenshot({path:path.join(process.env.RSK_SCREENSHOT_DIR,"server.png"),fullPage:true});
        serverBad=true;
        await loc("refresh").click();
        await page.waitForFunction(()=>document.getElementById("notice").textContent.includes("Unable to load"));
        assert.equal(await loc("services").textContent(),"");
        assert.ok(requests.every(([method,url])=>method==="GET"&&url!=="/api/job"));
        assert.deepEqual(errors,[]);
        console.log("PASS: shared controller/server mode, target policy, consent and password reset, job locking, stale profile, read-only API isolation, safe text rendering, mobile overflow and HTTP error");
    } finally { await browser.close(); }
})().catch(error=>{console.error(error);process.exitCode=1;}).finally(()=>server.close());

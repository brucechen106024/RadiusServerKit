// Actual Chromium regression of the shared frontend with mocked HTTP APIs.
// Dev-only: Node + Playwright + Chromium. No real SSH, sudo or remote deployment.
const assert = require("node:assert/strict");
const path = require("node:path");
const http = require("node:http");
const { chromium } = require("playwright");
const {build, deploy, controllerConfig:config, installApi, installJob, installed, webPassword, hostFingerprint, serverStatus, serverReports, generalConfig, job, maintenanceApi, renderPage:render} = require("./support/ui_fixtures");
let mode = "controller", requests = [], serverBad = false;
const api = installApi(), posts = api.posts;
const general = maintenanceApi(), jobHeaders = [];
const server = http.createServer(async (req,res) => {
    requests.push([req.method,req.url]);
    const reply = (status,payload,type="application/json") => {
        res.writeHead(status,{"Content-Type":type,"Cache-Control":"no-store"});
        res.end(type === "application/json" ? JSON.stringify(payload) : payload);
    };
    if (req.url === "/") return reply(200,render({controller:config,general:generalConfig}[mode]||{mode:"server",version:"fixture"}),"text/html");
    if (mode==="controller" && ["/api/job","/api/fingerprint","/api/install"].includes(req.url)) {
        assert.equal(req.headers["x-rsk-token"],config.token);
        const parts=[];
        for await (const chunk of req) parts.push(chunk);
        return reply(...api.handle(req.method,Buffer.concat(parts),req.url));
    }
    if (mode==="general") {
        if (req.url==="/api/job" && req.method==="POST") jobHeaders.push(req.headers);
        const parts=[];
        for await (const chunk of req) parts.push(chunk);
        return reply(...general.handle(req.method,req.url,Buffer.concat(parts)));
    }
    if (mode==="server" && req.method==="GET") {
        if(req.url==="/api/status") return reply(serverBad?503:200,serverStatus);
        if(req.url==="/api/reports") return reply(200,serverReports);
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
        api.job={state:"done",result:{exit_code:0,stdout:"fixture",stderr:""}};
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
        api.stale=true;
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

        // The installation section: fingerprint, both ticks, progress and the one-time password.
        await page.setViewportSize({width:1280,height:900});
        api.job={state:"idle"};
        await page.goto(url);
        const shot=async name=>{
            if(!process.env.RSK_SCREENSHOT_DIR)return;
            for (const [suffix,size] of [["desktop",{width:1280,height:900}],["narrow",{width:375,height:812}]]) {
                await page.setViewportSize(size);
                assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),true,name+" "+suffix);
                await page.screenshot({path:path.join(process.env.RSK_SCREENSHOT_DIR,name+"-"+suffix+".png"),fullPage:true});
            }
            await page.setViewportSize({width:1280,height:900});
        };
        assert.equal(await loc("install-identity").isVisible(),false);
        assert.equal(await loc("install-result").isVisible(),false);
        await loc("install-host").fill("192.0.2.7");
        await loc("install-username").fill("admin");
        await loc("install-password").fill("ssh-secret");
        await loc("install-fetch").click();
        await page.waitForFunction(t=>document.getElementById("install-fingerprint").textContent===t,hostFingerprint);
        assert.equal(await loc("install-start").isDisabled(),true);
        await loc("install-matched").check();
        await loc("install-confirm").check();
        await shot("install-ready");
        await loc("install-start").click();
        await page.waitForFunction(()=>document.getElementById("state").textContent==="running");
        assert.equal(api.installs[0].password,"ssh-secret");
        assert.equal(await loc("install-password").inputValue(),"");
        api.job=installJob("running","ddddddddr",{warnings:["WARNING: fixture warning"],access:{...installed,password:webPassword}});
        await page.waitForFunction(t=>document.getElementById("install-secret-value").textContent===t,webPassword);
        api.job=installJob("done","ddddddddd",{access:installed});
        await page.waitForFunction(()=>document.getElementById("install-state").textContent.includes("finished"));
        assert.equal(await loc("install-secret-value").isVisible(),true);
        assert.equal(await loc("install-lookup").isVisible(),false);
        assert.equal(await loc("install-tunnel").isVisible(),false);
        assert.equal(await loc("install-address").getAttribute("href"),installed.address);
        assert.equal((await loc("output").textContent()).includes(webPassword),false);
        await shot("install-done");
        await page.reload();
        await page.waitForFunction(()=>document.getElementById("install-state").textContent.includes("finished"));
        assert.equal(await loc("install-secret").isVisible(),false);
        assert.equal(await loc("install-lookup").isVisible(),true);
        api.job=installJob("failed","dddddfppp",{error:"Stopped at lab-setup. Completed: enroll, check, deploy, status. Not run: lab-preflight, test, status. Exit code 3.",
            access:{general:false,address:"https://192.0.2.7",first:true}});
        await page.waitForFunction(()=>document.getElementById("install-state").textContent.includes("failed"));
        assert.equal(await loc("install-tunnel").isVisible(),true);
        assert.equal(await loc("install-web").isVisible(),false);
        await shot("install-failed");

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
        assert.equal(await loc("maintenance-actions").count(),0);

        // General mode: the four operations, their confirmations and a restart of the web service.
        serverBad=false;
        mode="general";
        general.labReady=false;
        await page.setViewportSize({width:1280,height:900});
        await page.goto(url);
        const button=name=>page.getByRole("button",{name,exact:true});
        const names=["安裝測試工具","執行認證測試","回到上一版","修復服務"];
        await page.waitForFunction(()=>document.getElementById("maintenance-hint").textContent.includes("先執行"));
        for (const name of names) assert.equal(await button(name).isDisabled(),true,name);
        await loc("maintenance-confirm").check();
        assert.equal(await button("執行認證測試").isDisabled(),true);
        const finish=async (action,text)=>{
            general.job=job("done",action,text);
            await page.waitForFunction(t=>document.getElementById("maintenance-output").textContent===t,text);
        };
        const run=async (name,action)=>{
            await loc("maintenance-confirm").check();
            await button(name).click();
            await page.waitForFunction(()=>document.getElementById("maintenance-state").textContent.includes("進行中"));
            assert.equal(await loc("maintenance-confirm").isChecked(),false);
            assert.deepEqual(general.posts.at(-1),{action,confirm:true});
            assert.equal(jobHeaders.at(-1)["x-rsk-request"],"1");
            // A browser names the page's own origin, which the server compares with Host.
            assert.equal(jobHeaders.at(-1).origin,url);
        };
        general.labReady=true;
        await run("安裝測試工具","lab-setup");
        await finish("lab-setup","installed");
        await run("執行認證測試","test");
        await finish("test","PASS");
        await loc("maintenance-confirm").check();
        const asked=[];
        page.once("dialog",d=>{asked.push(d.message());return d.dismiss();});
        await button("回到上一版").click();
        assert.equal(asked.length,1);
        assert.equal(general.posts.length,2);
        page.once("dialog",d=>d.accept());
        await run("回到上一版","rollback");
        general.down=true;
        await page.waitForFunction(()=>document.getElementById("maintenance-hint").textContent.includes("重新連線中"));
        general.down=false;
        await finish("rollback","<img src=x onerror=alert(1)>");
        assert.equal(await loc("maintenance-output").locator("img").count(),0);
        await run("修復服務","repair");
        await finish("repair","repaired");
        // Long output is shown from its end.
        await finish("repair","line\n".repeat(200)+"last");
        assert.equal(await loc("maintenance-output").evaluate(o=>o.scrollTop>0 && o.scrollTop+o.clientHeight>=o.scrollHeight-1),true);
        assert.equal(await loc("notice").isHidden(),true);
        await page.setViewportSize({width:375,height:812});
        assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),true);
        if(process.env.RSK_SCREENSHOT_DIR)await page.screenshot({path:path.join(process.env.RSK_SCREENSHOT_DIR,"general.png"),fullPage:true});
        // A refused sign-in ends the polling.
        general.refuse=401;
        await page.waitForFunction(()=>document.getElementById("maintenance-hint").textContent.includes("重新登入"));
        const polls=general.polls;
        await page.waitForTimeout(3500);
        assert.equal(general.polls,polls);
        assert.deepEqual(errors,[]);
        console.log("PASS: shared controller/server mode, target policy, consent and password reset, job locking, stale profile, read-only API isolation, safe text rendering, mobile overflow and HTTP error");
    } finally { await browser.close(); }
})().catch(error=>{console.error(error);process.exitCode=1;}).finally(()=>server.close());

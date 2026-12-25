// Offline DOM/HTTP contract regression of the whole bundle. Node only; no actual SSH or browser.
const {finish} = require("./support/async");
const assert = require("node:assert/strict");
const {scripts, build, deploy, controllerConfig:config, staleTarget} = require("./support/ui_fixtures");
const {page, reply, tick} = require("./support/dom");
const make = (cfg, fetch) => page(scripts(), cfg, fetch);
finish(async () => {
    let job={state:"idle"},posts=[],stale=false,failStatus=false;
    const local=make(config,async(url,opts)=>{
        assert.equal(url,"/api/job");
        assert.equal(opts.headers["X-RSK-Token"],config.token);
        if(opts.method==="POST"){
            posts.push(JSON.parse(opts.body));
            if(stale)return reply(409,staleTarget);
            job={state:"running"};
            return reply(202,job);
        }
        if(failStatus)return reply(503,{});
        return reply(200,job);
    });
    const id=local.id;await tick();
    assert.equal(id("start").disabled,false);
    assert.match(id("target").textContent,/192\.0\.2\.2/);
    assert.equal(id("sudo").disabled,true);
    id("action").value="build-linux";id("action").onchange();
    assert.match(id("target").textContent,/192\.0\.2\.1/);
    assert.equal(id("start").disabled,true);
    id("confirm").checked=true;id("confirm").onchange();
    await id("start").onclick();await tick();
    assert.deepEqual(posts[0].reviewed_target,build);
    assert.equal(posts[0].sudo_password,"");
    assert.equal(id("action").disabled,true);
    job={state:"done",result:{exit_code:0}};await local.poll();
    id("action").value="deploy";id("action").onchange();
    id("sudo").value="fixture";id("confirm").checked=true;id("confirm").onchange();
    id("action").value="status";id("action").onchange();
    assert.equal(id("sudo").value,"");assert.equal(id("confirm").checked,false);
    id("action").value="deploy";id("action").onchange();
    id("sudo").value="fixture";id("confirm").checked=true;id("confirm").onchange();
    stale=true;await id("start").onclick();await tick();
    assert.deepEqual(posts[1].reviewed_target,deploy);
    assert.equal(id("sudo").value,"");assert.equal(id("confirm").checked,false);
    assert.equal(id("start").disabled,true);assert.match(id("fingerprint").textContent,/Profile changed/);
    await local.poll();await id("start").onclick();assert.equal(posts.length,2);
    failStatus=true;await local.poll();assert.equal(id("start").disabled,true);
    assert.match(id("notice").textContent,/Job status unavailable/);
    failStatus=false;await local.poll();
    assert.equal(id("notice").textContent,"");assert.equal(id("notice").hidden,true);
    // Copy puts exactly the shown output on the clipboard, and says when it cannot.
    id("output").textContent="line one\nline two";
    await id("copy").onclick();
    assert.equal(local.clipboard.text,"line one\nline two");assert.equal(id("copy").textContent,"Copied");
    local.clipboard.fails=true;await id("copy").onclick();
    assert.equal(id("copy").textContent,"Copy failed");
    id("refresh").onclick();assert.equal(local.refreshed(),true);
    const calls=[];let fail=false;
    const remote=make({mode:"server",version:"test"},async(url,opts)=>{
        calls.push([url,opts.method||"GET"]);
        if(url==="/api/status")return fail?reply(503,{}):reply(200,{services:{"rsk-radius":"active"},capabilities:{tools:{eapoltest:false}},limitations:["Read-only"]});
        if(url==="/api/reports")return reply(200,[{run_id:"0123456789ab",mode:"wired",status:"PASS",cases:[{detail:"<img src=x>"}]}]);
        throw Error("Unexpected request");
    });
    await tick();assert.equal(remote.id("start"),undefined);
    assert.match(remote.id("services").textContent,/active/);
    assert.match(remote.id("tools").textContent,/Missing/);
    assert.match(remote.id("detail").textContent,/<img src=x>/);
    assert.equal(remote.id("runs").children[0].children[4].children[0].href,"/api/report/0123456789ab");
    fail=true;await remote.id("refresh").onclick();await tick();
    assert.equal(remote.id("services").textContent,"");
    assert.match(remote.id("notice").textContent,/Unable to load/);
    assert.deepEqual(calls,[["/api/status","GET"],["/api/reports","GET"],["/api/status","GET"],["/api/reports","GET"]]);
    console.log("PASS: shared UI modes, operation selection, target snapshot, consent/password reset, stale-target refusal, status failures, read-only API isolation and reports");
});

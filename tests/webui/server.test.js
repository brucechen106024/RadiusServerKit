const {finish} = require("../support/async");
const assert = require("node:assert/strict");
const {scripts, generalConfig, job, maintenanceApi} = require("../support/ui_fixtures");
const {page, reply, tick} = require("../support/dom");

/** A general mode page over the fake API, with its buttons by operation. */
async function general(api = maintenanceApi()) {
    const requests = [];
    const held = new Map();
    const ui = page(scripts("common", "policy", "server"), generalConfig, async (url, options) => {
        requests.push({url, ...options});
        // Answered with what was true when asked, however late.
        const [status, data] = api.handle(options.method || "GET", url, options.body);
        await held.get(url);
        return reply(status, data);
    });
    const settle = async () => { for (let i = 0; i < 4; i++) await tick(); };
    ui.run("server()");
    await settle();
    const buttons = Object.fromEntries(generalConfig.operations.map(({action}, i) =>
        [action, ui.id("maintenance-actions").children[i]]));
    const box = ui.id("maintenance-confirm");
    const confirmBox = () => { box.checked = true; box.onchange(); };
    const press = async action => { await buttons[action].onclick(); await settle(); };
    const poll = async () => { ui.poll(); await settle(); };
    const disabled = () => Object.values(buttons).map(b => b.disabled);
    const text = id => ui.id("maintenance-" + id).textContent;
    /** Requests to `url` made from now on are not answered until the returned call. */
    const hold = url => {
        let release;
        held.set(url, new Promise(resolve => { release = resolve; }));
        const open = async () => { held.delete(url); release(); await settle(); };
        // Holds what is already out, and nothing after it.
        open.keep = () => held.delete(url);
        return open;
    };
    const count = url => requests.filter(r => r.url === url).length;
    const refresh = async () => { await ui.id("refresh").onclick(); await settle(); };
    return {api, ui, requests, buttons, box, confirmBox, press, poll, disabled, text, hold, count, refresh, settle};
}

async function maintenance() {
    const t = await general();
    assert.deepEqual(Object.values(t.buttons).map(b => b.textContent), ["安裝測試工具", "執行認證測試", "回到上一版", "修復服務"]);
    assert.deepEqual(t.disabled(), [true, true, true, true]);
    assert.match(t.text("hint"), /勾選確認/);
    assert.match(t.text("output"), /尚未執行/);
    t.confirmBox();
    assert.deepEqual(t.disabled(), [false, false, false, false]);

    // A refused second confirmation sends nothing.
    t.ui.dialog.answer = false;
    await t.press("rollback");
    assert.equal(t.ui.dialog.asked.length, 1);
    assert.equal(t.api.posts.length, 0);
    t.ui.dialog.answer = true;
    await t.press("rollback");
    assert.deepEqual(t.api.posts, [{action:"rollback", confirm:true}]);
    const post = t.requests.find(r => r.method === "POST");
    assert.equal(post.url, "/api/job");
    assert.equal(post.headers["X-RSK-Request"], "1");
    assert.equal(post.headers["Content-Type"], "application/json");
    // Default mode: with same-origin and no-referrer the browser would send Origin: null.
    assert.equal(post.mode, undefined);
    assert.equal(t.box.checked, false);
    assert.equal(t.box.disabled, true);
    assert.deepEqual(t.disabled(), [true, true, true, true]);
    assert.match(t.text("state"), /回到上一版.*進行中/);

    // The service restarts under the job: the page keeps asking, then shows the result.
    t.api.down = true;
    await t.poll();
    assert.match(t.text("hint"), /重新連線中/);
    t.api.down = false;
    t.api.job = job("done", "rollback", "<b>switched back</b>");
    await t.poll();
    assert.equal(t.text("output"), "<b>switched back</b>");
    assert.match(t.text("state"), /成功/);
    assert.doesNotMatch(t.text("hint"), /重新連線中/);
    t.confirmBox();
    assert.deepEqual(t.disabled(), [false, false, false, false]);

    // Only the other operations ask once.
    t.ui.dialog.asked.length = 0;
    await t.press("repair");
    assert.equal(t.ui.dialog.asked.length, 0);
    t.api.job = job("overdue", "repair");
    await t.poll();
    assert.match(t.text("state"), /逾時/);
    assert.match(t.text("hint"), /超過 30 分鐘/);
    t.api.job = job("failed", "repair", "no");
    await t.poll();
    assert.match(t.text("state"), /失敗/);

    // Without the tools the test is off; it comes on when their installation has finished.
    const api = maintenanceApi();
    api.labReady = false;
    const bare = await general(api);
    bare.confirmBox();
    assert.deepEqual(bare.disabled(), [false, true, false, false]);
    assert.match(bare.text("hint"), /先執行「安裝測試工具」/);
    await bare.press("lab-setup");
    api.labReady = true;
    api.job = job("done", "lab-setup");
    await bare.poll();
    bare.confirmBox();
    assert.equal(bare.buttons.test.disabled, false);

    // Another operation got there first: the answer is that job, and the page says so.
    const busy = await general();
    busy.confirmBox();
    busy.api.job = job("running", "repair");
    await busy.press("test");
    assert.match(busy.text("message"), /修復服務.*執行認證測試.*沒有啟動/);
    assert.match(busy.text("state"), /修復服務/);
}

async function lostAndRefused() {
    for (const [status, words] of [[401, /重新登入/], [429, /鎖定/]]) {
        // Refused while polling: every further try would count against the five.
        const t = await general();
        t.confirmBox();
        t.api.refuse = status;
        await t.poll();
        const sent = t.requests.length;
        await t.poll();
        await t.poll();
        assert.equal(t.requests.length, sent, String(status));
        assert.match(t.text("hint"), words);
        assert.deepEqual(t.disabled(), [true, true, true, true]);
        // Refused when starting.
        const p = await general();
        p.confirmBox();
        p.api.refuse = status;
        await p.press("repair");
        const after = p.requests.length;
        await p.poll();
        assert.equal(p.requests.length, after, String(status));
        assert.match(p.text("hint"), words);
        // Refused from the first load.
        const api = maintenanceApi();
        api.refuse = status;
        const l = await general(api);
        const loaded = l.requests.length;
        await l.poll();
        assert.equal(l.requests.length, loaded, String(status));
    }
    for (const [status, words] of [[403, /來源不符/], [400, /不接受/], [503, /無法確認/]]) {
        const t = await general();
        t.confirmBox();
        t.api.refuse = status;
        await t.press("repair");
        assert.match(t.text("message"), words);
        assert.equal(t.box.checked, false);
        // Not a sign-in problem: the page keeps polling and recovers.
        t.api.refuse = 0;
        await t.poll();
        t.confirmBox();
        assert.equal(t.buttons.repair.disabled, false);
    }
}

/** Answers `status` for one URL only. */
function refusing(url, status) {
    const api = maintenanceApi(), handle = api.handle;
    api.only = true;
    api.handle = (method, asked, body) => api.only && asked === url ? [status, {}] : handle(method, asked, body);
    return api;
}

async function nothingIsSentAfterARefusal() {
    for (const status of [401, 429]) {
        const t = await general();
        t.api.refuse = status;
        await t.poll();
        const sent = t.requests.length;
        await t.refresh();
        await t.refresh();
        assert.equal(t.requests.length, sent, "Refresh after " + status);
        assert.equal(t.ui.refreshed(), true, "the button reloads the page");
    }
    // A second read asked for while the first was still out.
    const t = await general();
    const release = t.hold("/api/status");
    // Neither is awaited: the first is still out.
    void t.ui.id("refresh").onclick();
    void t.ui.id("refresh").onclick();
    t.api.refuse = 401;
    await t.poll();
    const sent = t.requests.length;
    await release();
    assert.equal(t.requests.length, sent, "queued rerun");
    // Refused for the reports alone.
    const r = await general(refusing("/api/reports", 429));
    const loaded = r.requests.length;
    await r.refresh();
    await r.poll();
    assert.equal(r.requests.length, loaded, "reports refused");
    // Developer mode has no panel.
    let calls = 0;
    const ui = page(scripts("common", "policy", "server"), {mode:"server", version:"t"}, async () => (calls++, reply(401, {})));
    ui.run("server()");
    await tick(); await tick();
    const first = calls;
    await ui.id("refresh").onclick(); await tick();
    assert.equal(calls, first, "developer mode");
}

async function aLostJobHasAnUnknownResult() {
    const t = await general();
    t.confirmBox();
    await t.press("repair");
    t.api.job = job("idle");
    await t.poll();
    await t.poll();
    assert.match(t.text("state"), /修復服務.*結果未知/);
    assert.match(t.text("output"), /服務狀態/);
    assert.doesNotMatch(t.text("state") + t.text("output"), /尚未執行/);
    t.api.job = job("done", "test", "PASS");
    await t.poll();
    assert.match(t.text("state"), /成功/);
    assert.equal(t.text("output"), "PASS");
}

async function oldErrorMessagesAreCleared() {
    const t = await general();
    t.confirmBox();
    t.api.refuse = 503;
    await t.press("repair");
    assert.match(t.text("message"), /無法確認/);
    t.api.refuse = 0;
    await t.poll();
    await t.poll();
    // The same job as before the start: what is shown is not this attempt's result.
    assert.match(t.text("message"), /沒有看到這次操作啟動，上面是先前的結果，請再試一次/);
    // It did start after all: the job says so.
    t.confirmBox();
    t.api.refuse = 503;
    await t.press("repair");
    t.api.refuse = 0;
    t.api.job = job("running", "repair");
    await t.poll();
    assert.equal(t.text("message"), "");
    t.api.job = job("done", "repair");
    await t.poll();
    // A definite refusal stays readable until something happens.
    t.confirmBox();
    t.api.refuse = 403;
    const release = t.hold("/api/job");
    const pressed = t.buttons.repair.onclick();
    t.api.refuse = 0;
    await release();
    await pressed;
    await t.settle();
    await t.poll();
    assert.match(t.text("message"), /來源不符/);
    t.api.job = job("done", "test", "PASS");
    await t.poll();
    assert.equal(t.text("message"), "");
    // So does the notice that another job was in the way, until that job moves on.
    t.api.job = job("running", "repair");
    t.confirmBox();
    await t.press("test");
    assert.match(t.text("message"), /沒有啟動/);
    t.api.job = job("done", "repair");
    await t.poll();
    assert.equal(t.text("message"), "");
}

async function theConfirmationDoesNotOutliveAChange() {
    const t = await general();
    t.confirmBox();
    await t.poll();
    assert.equal(t.box.checked, true, "nothing changed");
    t.api.job = job("running", "repair");
    await t.poll();
    assert.equal(t.box.checked, false, "started elsewhere");
    t.api.job = job("done", "repair");
    await t.poll();
    t.confirmBox();
    t.api.job = job("done", "test", "PASS");
    await t.poll();
    assert.equal(t.box.checked, false, "started and finished elsewhere");
    t.confirmBox();
    t.api.down = true;
    await t.poll();
    assert.equal(t.box.checked, false, "disconnected");
    t.confirmBox();
    t.api.down = false;
    await t.poll();
    assert.equal(t.box.checked, false, "reconnected");
}

async function outputIsWrittenOnlyWhenItChanges() {
    const t = await general();
    const output = t.ui.id("maintenance-output");
    output.scrollHeight = 900;
    t.api.job = job("done", "test", "a long result");
    await t.poll();
    assert.equal(output.scrollTop, 900, "the end is shown");
    // Where the reader has scrolled to, and what is selected, stay.
    output.scrollTop = 10;
    const writes = output.writes;
    await t.poll();
    await t.refresh();
    assert.equal(output.writes, writes);
    assert.equal(output.scrollTop, 10);
}

/** An answer to a poll sent before the start must not undo what the start reported. */
async function aStalePollIsIgnored() {
    const t = await general();
    const release = t.hold("/api/job");
    t.ui.poll();
    // Later requests are answered at once.
    release.keep();
    t.confirmBox();
    await t.press("repair");
    await release();
    assert.match(t.text("state"), /進行中/);
}

async function pollsDoNotOverlap() {
    const t = await general();
    const release = t.hold("/api/job");
    await t.poll();
    const sent = t.count("/api/job");
    await t.poll();
    await t.poll();
    assert.equal(t.count("/api/job"), sent);
    await release();
}

async function aRefusedStatusStopsThePolling() {
    const api = refusing("/api/status", 401);
    api.only = false;
    const t = await general(api);
    api.only = true;
    await t.refresh();
    const sent = t.requests.length;
    await t.poll();
    assert.equal(t.requests.length, sent);
    assert.match(t.text("hint"), /重新登入/);
}

async function theStatusIsReadAgainAfterReconnecting() {
    const t = await general();
    t.api.down = true;
    await t.poll();
    t.api.down = false;
    const read = t.count("/api/status");
    await t.poll();
    assert.equal(t.count("/api/status"), read + 1);
}

finish(async () => {
    const methods = new Set();
    const ui = page(scripts("common", "policy", "server"), {mode:"server", version:"t"}, async (url, options) => {
        methods.add(options.method || "GET");
        return url === "/api/status" ? reply(200, {services:{web:"active"}, limitations:[]}) : reply(200, []);
    });
    ui.run("server()");
    await tick();
    assert.match(ui.id("services").textContent, /active/);
    assert.match(ui.id("runs").textContent, /No test runs recorded/);
    assert.deepEqual([...methods], ["GET"]);
    assert.equal(ui.id("maintenance").children.length, 0);
    assert.equal(ui.id("maintenance-actions"), undefined);
    await maintenance();
    await lostAndRefused();
    const failures = [];
    for (const test of [nothingIsSentAfterARefusal, aLostJobHasAnUnknownResult, oldErrorMessagesAreCleared,
        theConfirmationDoesNotOutliveAChange, outputIsWrittenOnlyWhenItChanges, aStalePollIsIgnored,
        pollsDoNotOverlap, aRefusedStatusStopsThePolling, theStatusIsReadAgainAfterReconnecting]) {
        await test().catch(error => failures.push(test.name + ": " + error.message.split("\n").slice(0, 3).join(" ")));
    }
    assert.deepEqual(failures, []);
    console.log("PASS: webui server");
});

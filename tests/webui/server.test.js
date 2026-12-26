const {finish} = require("../support/async");
const assert = require("node:assert/strict");
const {scripts, generalConfig, job, maintenanceApi} = require("../support/ui_fixtures");
const {page, reply, tick} = require("../support/dom");

/** A general mode page over the fake API, with its buttons by operation. */
async function general(api = maintenanceApi()) {
    const requests = [];
    const ui = page(scripts("common", "policy", "server"), generalConfig, async (url, options) => {
        requests.push({url, ...options});
        const [status, data] = api.handle(options.method || "GET", url, options.body);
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
    return {api, ui, requests, buttons, box, confirmBox, press, poll, disabled, text};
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
    console.log("PASS: webui server");
});

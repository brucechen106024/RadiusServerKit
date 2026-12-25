const assert = require("node:assert/strict");
const {scripts} = require("../support/ui_fixtures");
const {page, reply, tick} = require("../support/dom");

(async () => {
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
    console.log("PASS: webui server");
})().catch(e => {console.error(e); process.exitCode = 1;});

const assert = require("node:assert/strict");
const {scripts, controllerConfig:config} = require("../support/ui_fixtures");
const {page, reply, tick} = require("../support/dom");

(async () => {
    const posts = [];
    const ui = page(scripts("common", "policy", "controller"), config, async (url, options) => {
        if (options.method !== "POST") return reply(200, {state:"idle"});
        posts.push(JSON.parse(options.body));
        return reply(202, {state:"running"});
    });
    ui.run("controller()");
    await tick();
    assert.equal(ui.id("action").children.length, config.operations.length);
    ui.id("action").value = "deploy";
    ui.id("action").onchange();
    assert.equal(ui.id("start").disabled, true);
    ui.id("confirm").checked = true;
    ui.id("confirm").onchange();
    ui.id("sudo").value = "synthetic";
    await ui.id("start").onclick();
    assert.equal(posts[0].sudo_password, "synthetic");
    assert.equal(ui.id("sudo").value, "");
    assert.equal(ui.id("confirm").checked, false);
    console.log("PASS: webui controller");
})().catch(e => {console.error(e); process.exitCode = 1;});

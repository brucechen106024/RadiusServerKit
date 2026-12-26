const {finish} = require("../support/async");
const assert = require("node:assert/strict");
const {scripts} = require("../support/ui_fixtures");
const {page, reply, tick} = require("../support/dom");

finish(async () => {
    let response = reply(200, {a:1});
    const ui = page(scripts("common"), {mode:"server", version:"9.9"}, async () => response);
    ui.run('showNotice("trouble")');
    assert.equal(ui.id("notice").textContent, "trouble");
    assert.equal(ui.id("notice").hidden, false);
    ui.run('showNotice("")');
    assert.equal(ui.id("notice").hidden, true);
    const node = ui.run('el("td", "<b>", "x")');
    assert.deepEqual([node.tag, node.textContent, node.className], ["td", "<b>", "x"]);
    ui.run('mount("server-template", "Title", "Where", "What", "Mode")');
    assert.equal(ui.id("mode-badge").textContent, "Mode · 9.9");
    assert.equal(ui.id("page-title").textContent, "Title");
    assert.equal((await ui.run('getJson("/x")')).a, 1);
    response = reply(503, {});
    await assert.rejects(ui.run('getJson("/x")'), /503/);
    // The caller tells a refused sign-in from an outage by the status.
    await assert.rejects(ui.run('getJson("/x")'), error => error.status === 503);
    ui.run('mount("controller-template", "T", "C", "D", "M"); bindCopy($("copy"), $("output"))');
    ui.id("output").textContent = "shown";
    await ui.id("copy").onclick(); await tick();
    assert.equal(ui.clipboard.text, "shown");
    ui.clipboard.fails = true;
    await ui.id("copy").onclick();
    assert.equal(ui.id("copy").textContent, "Copy failed");
    console.log("PASS: webui common");
});

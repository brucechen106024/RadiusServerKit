const assert = require("node:assert/strict");
const {scripts, bundled} = require("../support/ui_fixtures");
const {page} = require("../support/dom");

// The entry point picks a mode and nothing else.
const stubs = 'var picked=[]; function controller(){picked.push("controller")} function server(){picked.push("server")}';
const boot = mode => page(scripts("common") + stubs + scripts("main"), {mode, version:"t"});
for (const mode of ["controller", "server"]) assert.equal(boot(mode).run("picked.join()"), mode);
const other = boot("other");
assert.equal(other.run("picked.length"), 0);
assert.match(other.id("notice").textContent, /Unsupported UI mode/);
// The page is assembled in this order.
assert.deepEqual(bundled(), ["common", "policy", "install", "controller", "server", "main"]);
console.log("PASS: webui main");

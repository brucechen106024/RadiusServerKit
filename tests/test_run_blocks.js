// Which checks tests/run.js runs for the given arguments.
const assert = require("node:assert/strict");
const {plan} = require("./support/checks");

const windows = {linux:false, hasLinuxTarget:true};
const names = result => result.checks.filter(check => !check[3]).map(check => check[0]);
const command = result => result.checks.map(check => [check[1], ...check[2]].join(" "));

// No block: everything that can run here.
assert.deepEqual(names(plan([], windows)), ["format", "rust", "linux-typecheck", "runner", "ui-dom"]);
assert.ok(names(plan(["--browser"], windows)).includes("ui-browser"));

// One module of one crate runs only its own tests.
assert.deepEqual(command(plan(["rsk-ssh::hostkey"], windows)), ["cargo test --locked -p rsk-ssh hostkey::"]);
assert.deepEqual(command(plan(["rsk-pki"], windows)), ["cargo test --locked -p rsk-pki"]);
assert.deepEqual(names(plan(["webui"], windows)), ["ui-dom"]);
assert.deepEqual(names(plan(["webui", "--browser"], windows)), ["ui-dom", "ui-browser"]);

// Cargo reports success when a filter matches nothing, so that must be an error here.
assert.match(plan(["rsk-pki::lib"], windows).error, /no tests/);
assert.match(plan(["rsk-ssh::nothing"], windows).error, /Unknown block/);
assert.match(plan(["rsk-nothing"], windows).error, /Unknown block/);
assert.match(plan(["--brower"], windows).error, /Unknown argument/);



// Every module that has functions has tests: none may drift back to untested.
const fs = require("node:fs");
const path = require("node:path");
const {root} = require("./support/checks");
const untested = [];
for (const base of ["crates", "apps"]) {
    for (const crate of fs.readdirSync(path.join(root, base))) {
        const src = path.join(root, base, crate, "src");
        for (const file of fs.readdirSync(src)) {
            const text = fs.readFileSync(path.join(src, file), "utf8");
            const hasCode = /^\s*(pub(\(crate\))? )?(async )?fn /m.test(text);
            if (hasCode && !/#\[(tokio::)?test\b/.test(text)) untested.push(crate + "::" + file.slice(0, -3));
        }
    }
}
assert.deepEqual(untested, [], "modules without tests");
// Entry points have no module path; their block is everything that is not another module.
const entry = command(plan(["rsk-lab::lib"], windows))[0];
assert.match(entry, /^cargo test --locked -p rsk-lab -- .*--skip wired::/);
assert.doesNotMatch(entry, /--skip lib::/);

console.log("PASS: check selection by block, no untested module");

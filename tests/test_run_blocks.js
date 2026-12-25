// Which checks tests/run.js runs for the given arguments.
const assert = require("node:assert/strict");
const {plan} = require("./support/checks");

const windows = {linux:false, hasLinuxTarget:true};
const names = result => result.checks.filter(check => !check[3]).map(check => check[0]);
const command = result => result.checks.map(check => [check[1], ...check[2]].join(" "));

const units = ["webui::common", "webui::controller", "webui::main", "webui::policy", "webui::server"];

// No block: everything that can run here.
assert.deepEqual(names(plan([], windows)), ["format", "rust", "linux-typecheck", "runner", ...units, "ui-dom"]);
assert.ok(names(plan(["--browser"], windows)).includes("ui-browser"));

// One module of one crate runs only its own tests.
assert.deepEqual(command(plan(["rsk-ssh::hostkey"], windows)), ["cargo test --locked -p rsk-ssh hostkey::"]);
assert.deepEqual(command(plan(["rsk-pki"], windows)), ["cargo test --locked -p rsk-pki"]);
assert.deepEqual(names(plan(["webui"], windows)), [...units, "ui-dom"]);
assert.deepEqual(names(plan(["webui", "--browser"], windows)), [...units, "ui-dom", "ui-browser"]);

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

// The WebUI and the deployment scripts are blocks too: each file has its own test.
const files = (dir, ext) => fs.existsSync(path.join(root, dir))
    ? fs.readdirSync(path.join(root, dir)).filter(name => name.endsWith(ext)).map(name => name.slice(0, -ext.length)) : [];
for (const [sources, ext, tests, suffix] of [["webui/js", ".js", "tests/webui", ".test.js"], ["scripts/lib", ".sh", "tests/shell", ".test.sh"]]) {
    const blocks = files(sources, ext);
    assert.ok(blocks.length, sources + " has no blocks");
    assert.deepEqual(blocks.filter(name => !files(tests, suffix).includes(name)), [], "blocks without a test in " + tests);
}
assert.deepEqual(names(plan(["webui::policy"], windows)), ["webui::policy"]);
assert.match(plan(["webui::nothing"], windows).error, /Unknown block/);
assert.deepEqual(plan(["shell::health"], windows).checks.map(c => [c[0], c[3]]), [["shell::health", "needs Linux"]]);
assert.equal(plan(["shell::health"], {linux:true, hasLinuxTarget:true}).checks[0][3], "");
assert.match(plan(["shell::nothing"], {linux:true, hasLinuxTarget:true}).error, /Unknown block/);
console.log("PASS: every WebUI and script block is tested");

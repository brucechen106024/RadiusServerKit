// Which checks tests/run.js runs for the given arguments.
const assert = require("node:assert/strict");
const {plan, exitCode, ranTests, spawnOptions} = require("./support/checks");

const windows = {linux:false, hasLinuxTarget:true};
const names = result => result.checks.filter(check => !check[3]).map(check => check[0]);
const command = result => result.checks.map(check => [check[1], ...check[2]].join(" "));

const units = ["webui::common", "webui::controller", "webui::install", "webui::main", "webui::policy", "webui::server"];

// No block: everything that can run here.
assert.deepEqual(names(plan([], windows)), ["format", "rust", "linux-typecheck", "runner", ...units, "ui-dom", "launchers"]);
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

// A requested block that did not run is not a success; a full run may skip the other platform.
const skipped = [["shell::health", "NOT_RUN", "needs Linux"]];
assert.equal(exitCode(skipped, true), 2);
assert.equal(exitCode(skipped, false), 0);
assert.equal(exitCode([["x", "FAIL", ""], ...skipped], true), 1);
assert.equal(exitCode([["x", "PASS", ""]], true), 0);
assert.equal(plan(["rsk-pki"], windows).explicit, true);
assert.equal(plan([], windows).explicit, false);
// Cargo would run nothing on Linux and report success.
assert.match(plan(["rsk-ssh::openssh"], {linux:true, hasLinuxTarget:true}).checks[0][3], /Windows/);
assert.equal(plan(["rsk-ssh::openssh"], windows).checks[0][3], "");

// An asynchronous test that never finishes must fail, and every one must use that wrapper.
const {spawnSync} = require("node:child_process");
const hung = spawnSync(process.execPath, ["-e",
    'require(' + JSON.stringify(path.join(root, "tests/support/async")) + ').finish(() => new Promise(() => {}))']);
assert.equal(hung.status, 1, String(hung.stderr));
for (const file of ["tests/test_ui_dom.js", ...files("tests/webui", ".test.js").map(n => "tests/webui/" + n + ".test.js")]) {
    const text = fs.readFileSync(path.join(root, file), "utf8");
    assert.ok(!/^\(async /m.test(text), file + " must use support/async");
}
console.log("PASS: nothing reports success without running");

// A crate that uses the shared test support must ask for it, or it only builds alongside others.
for (const dir of ["crates", "apps"].flatMap(base => fs.readdirSync(path.join(root, base)).map(name => path.join(root, base, name)))) {
    const src = path.join(dir, "src");
    if (!fs.readdirSync(src).some(name => fs.readFileSync(path.join(src, name), "utf8").includes("rsk_core::testing"))) continue;
    const dev = fs.readFileSync(path.join(dir, "Cargo.toml"), "utf8").split("[dev-dependencies]")[1] || "";
    assert.match(dev, /rsk-core.*test-support/, path.basename(dir) + " uses rsk_core::testing without test-support");
}
console.log("PASS: every crate builds its tests alone");

// Asking for the WebUI without --browser asks for nothing that cannot run.
for (const args of [["webui"], ["webui::policy"], ["rsk-pki"]])
    assert.deepEqual(plan(args, windows).checks.filter(c => c[3]), [], args.join(" "));
// Cargo succeeds when nothing matched: a block counts only if a test ran.
assert.equal(ranTests("running 0 tests\ntest result: ok. 0 passed; 0 failed; 0 ignored"), false);
assert.equal(ranTests("test result: ok. 0 passed;\ntest result: ok. 3 passed; 0 failed"), true);
console.log("PASS: a block passes only when it ran");

// Reading a block's output must not cut a long run off.
const long = spawnSync(process.execPath, ["-e", 'process.stdout.write("x".repeat(8 << 20))'], spawnOptions(root, true));
assert.equal(long.status, 0, String(long.error));
assert.equal(long.stdout.length, 8 << 20);
console.log("PASS: long output is read whole");

// The Windows launchers are one block; cmd exists only there.
assert.deepEqual(command(plan(["launchers"], windows)), [process.execPath + " tests/test_launchers.js"]);
assert.equal(plan(["launchers"], {linux:true, hasLinuxTarget:true}).checks[0][3], "needs Windows");
console.log("PASS: the launchers are a block");

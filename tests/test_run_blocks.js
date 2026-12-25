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
assert.match(plan(["rsk-ssh::client"], windows).error, /no tests/);
assert.match(plan(["rsk-ssh::nothing"], windows).error, /Unknown block/);
assert.match(plan(["rsk-nothing"], windows).error, /Unknown block/);
assert.match(plan(["--brower"], windows).error, /Unknown argument/);

console.log("PASS: check selection by block");

// Single entry point for every offline check. Dev-only: not part of the product runtime.
// Usage: node tests/run.js [--browser] [webui | crate | crate::module ...]
const {spawnSync} = require("node:child_process");
const {plan, exitCode, root, linuxTarget} = require("./support/checks");

const linux = process.platform === "linux";
// Lets a non-Linux host type-check the cfg(unix) code.
const hasLinuxTarget = linux || (spawnSync("rustup", ["target", "list", "--installed"], {encoding:"utf8"}).stdout || "").includes(linuxTarget);
const {checks, explicit, error} = plan(process.argv.slice(2), {linux, hasLinuxTarget});
if (error) {
    console.error(error);
    process.exit(2);
}

const failed = new Set();
const results = checks.map(([name, command, args, skip]) => {
    // Never test a helper left over from an earlier build.
    if (!skip && name === "pki" && failed.has("helper-build")) skip = "helper-build failed";
    if (skip) return [name, "NOT_RUN", skip];
    console.log("\n== " + name);
    const {status, error:failure} = spawnSync(command, args, {cwd:root, stdio:"inherit"});
    if (status === 0) return [name, "PASS", ""];
    failed.add(name);
    return [name, "FAIL", failure ? failure.message : "exit " + status];
});

console.log("\n== summary");
for (const [name, state, note] of results) console.log(state.padEnd(8) + name + (note ? "  (" + note + ")" : ""));
process.exitCode = exitCode(results, explicit);

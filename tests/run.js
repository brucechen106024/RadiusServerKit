// Single entry point for every offline check. Dev-only: not part of the product runtime.
// Usage: node tests/run.js [--browser]   (--browser needs Playwright and a Chromium/Edge)
const {spawnSync} = require("node:child_process");
const path = require("node:path");

const root = path.resolve(__dirname, "..");
const linux = process.platform === "linux";
const args = process.argv.slice(2);
const unknown = args.filter(arg => arg !== "--browser");
if (unknown.length) {
    console.error("Unknown argument: " + unknown.join(" ") + " (only --browser)");
    process.exit(2);
}
const browser = args.includes("--browser");
// Lets a non-Linux host type-check the cfg(unix) code.
const linuxTarget = "x86_64-unknown-linux-gnu";
const hasLinuxTarget = linux || (spawnSync("rustup", ["target", "list", "--installed"], {encoding:"utf8"}).stdout || "").includes(linuxTarget);

// [name, command, args, reason it does not run here]
const checks = [
    ["format", "cargo", ["fmt", "--all", "--", "--check"]],
    ["rust", "cargo", ["test", "--locked", "--workspace"]],
    ["linux-typecheck", "cargo", ["check", "--locked", "--workspace", "--all-targets", "--target", linuxTarget],
        linux ? "covered by rust" : hasLinuxTarget ? "" : "rustup target add " + linuxTarget],
    ["ui-dom", process.execPath, ["tests/test_ui_dom.js"]],
    ["ui-browser", process.execPath, ["tests/test_ui_browser.js"], browser ? "" : "pass --browser"],
    ["manage-baseline", "bash", ["tests/test_manage_baseline.sh"], linux ? "" : "needs Linux"],
    ["helper-build", "cargo", ["build", "--locked", "-p", "rsk-helper", "--target-dir", "target"], linux ? "" : "needs Linux"],
    ["pki", "bash", ["tests/test_pki.sh", "target/debug/rsk-helper"], linux ? "" : "needs Linux"],
];

const failed = new Set();
const results = checks.map(([name, command, args, skip]) => {
    // Never test a helper left over from an earlier build.
    if (!skip && name === "pki" && failed.has("helper-build")) skip = "helper-build failed";
    if (skip) return [name, "NOT_RUN", skip];
    console.log("\n== " + name);
    const {status, error} = spawnSync(command, args, {cwd:root, stdio:"inherit"});
    if (status === 0) return [name, "PASS", ""];
    failed.add(name);
    return [name, "FAIL", error ? error.message : "exit " + status];
});

console.log("\n== summary");
for (const [name, state, note] of results) console.log(state.padEnd(8) + name + (note ? "  (" + note + ")" : ""));
process.exitCode = results.some(r => r[1] === "FAIL") ? 1 : 0;

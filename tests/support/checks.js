// The checks behind tests/run.js, and the selection of a single block.
const fs = require("node:fs");
const path = require("node:path");

const root = path.resolve(__dirname, "../..");
const linuxTarget = "x86_64-unknown-linux-gnu";

function crateDir(crate) {
    return ["crates", "apps"].map(base => path.join(root, base, crate)).find(dir => fs.existsSync(dir));
}

/** `crate` or `crate::module` as a cargo test check, or a reason it cannot be run. */
function crateCheck(block) {
    const [crate, module, ...rest] = block.split("::");
    const dir = crateDir(crate);
    const file = dir && module && path.join(dir, "src", module + ".rs");
    if (!dir || rest.length || (module && !fs.existsSync(file))) return {error:"Unknown block: " + block};
    // Cargo reports success when a filter matches nothing.
    if (module && !/#\[(tokio::)?test\b/.test(fs.readFileSync(file, "utf8"))) return {error:block + " has no tests"};
    const args = ["test", "--locked", "-p", crate];
    if (module === "main" || module === "lib") {
        const others = fs.readdirSync(path.join(dir, "src")).map(name => name.slice(0, -3))
            .filter(name => name !== module);
        args.push("--", ...others.flatMap(name => ["--skip", name + "::"]));
    } else if (module) {
        args.push(module + "::");
    }
    return {check:[block, "cargo", args, ""]};
}

/** {checks:[[name, command, args, why it does not run]]} or {error}. */
function plan(argv, {linux, hasLinuxTarget}) {
    const unknown = argv.filter(arg => arg.startsWith("-") && arg !== "--browser");
    if (unknown.length) return {error:"Unknown argument: " + unknown.join(" ") + " (only --browser)"};
    const browser = argv.includes("--browser");
    const blocks = argv.filter(arg => !arg.startsWith("-"));
    const node = process.execPath;
    const webui = [
        ["ui-dom", node, ["tests/test_ui_dom.js"], ""],
        ["ui-browser", node, ["tests/test_ui_browser.js"], browser ? "" : "pass --browser"],
    ];
    if (blocks.length) {
        const checks = [];
        for (const block of blocks) {
            if (block === "webui") { checks.push(...webui); continue; }
            const {check, error} = crateCheck(block);
            if (error) return {error};
            checks.push(check);
        }
        return {checks};
    }
    const needsLinux = linux ? "" : "needs Linux";
    return {checks:[
        ["format", "cargo", ["fmt", "--all", "--", "--check"], ""],
        ["rust", "cargo", ["test", "--locked", "--workspace"], ""],
        ["linux-typecheck", "cargo", ["check", "--locked", "--workspace", "--all-targets", "--target", linuxTarget],
            linux ? "covered by rust" : hasLinuxTarget ? "" : "rustup target add " + linuxTarget],
        ["runner", node, ["tests/test_run_blocks.js"], ""],
        ...webui,
        ["manage-baseline", "bash", ["tests/test_manage_baseline.sh"], needsLinux],
        ["helper-build", "cargo", ["build", "--locked", "-p", "rsk-helper", "--target-dir", "target"], needsLinux],
        ["pki", "bash", ["tests/test_pki.sh", "target/debug/rsk-helper"], needsLinux],
    ]};
}

module.exports = {plan, root, linuxTarget};

// The checks behind tests/run.js, and the selection of a single block.
const fs = require("node:fs");
const path = require("node:path");

const root = path.resolve(__dirname, "../..");
const linuxTarget = "x86_64-unknown-linux-gnu";

function crateDir(crate) {
    return ["crates", "apps"].map(base => path.join(root, base, crate)).find(dir => fs.existsSync(dir));
}

/** `crate` or `crate::module` as a cargo test check, or a reason it cannot be run. */
function crateCheck(block, linux) {
    const [crate, module, ...rest] = block.split("::");
    const dir = crateDir(crate);
    const file = dir && module && path.join(dir, "src", module + ".rs");
    if (!dir || rest.length || (module && !fs.existsSync(file))) return {error:"Unknown block: " + block};
    // Cargo reports success when a filter matches nothing.
    const source = module ? fs.readFileSync(file, "utf8") : "";
    if (module && !/#\[(tokio::)?test\b/.test(source)) return {error:block + " has no tests"};
    const windowsOnly = /#\[cfg\(all\(test, *windows\)\)\]/.test(source) && !/#\[cfg\(test\)\]/.test(source);
    const args = ["test", "--locked", "-p", crate];
    if (module === "main" || module === "lib") {
        const others = fs.readdirSync(path.join(dir, "src")).map(name => name.slice(0, -3))
            .filter(name => name !== module);
        args.push("--", ...others.flatMap(name => ["--skip", name + "::"]));
    } else if (module) {
        args.push(module + "::");
    }
    return {check:[block, "cargo", args, windowsOnly && linux ? "its tests run on Windows only" : ""]};
}

/** `webui::name` or `shell::name`: one file of webui/js or scripts/lib. */
function fileCheck(block, linux) {
    const [kind, name] = block.split("::");
    const test = "tests/" + kind + "/" + name + ".test." + (kind === "webui" ? "js" : "sh");
    if (!/^\w+$/.test(name) || !fs.existsSync(path.join(root, test))) return {error:"Unknown block: " + block};
    if (kind === "webui") return {check:[block, process.execPath, [test], ""]};
    return {check:[block, "bash", ["tests/shell/run.sh", name], linux ? "" : "needs Linux"]};
}

const launchers = linux => ["launchers", process.execPath, ["tests/test_launchers.js"], linux ? "needs Windows" : ""];

/** {checks:[[name, command, args, why it does not run]]} or {error}. */
function plan(argv, {linux, hasLinuxTarget}) {
    const unknown = argv.filter(arg => arg.startsWith("-") && arg !== "--browser");
    if (unknown.length) return {error:"Unknown argument: " + unknown.join(" ") + " (only --browser)"};
    const browser = argv.includes("--browser");
    const blocks = argv.filter(arg => !arg.startsWith("-"));
    const node = process.execPath;
    const units = fs.readdirSync(path.join(root, "tests/webui")).filter(name => name.endsWith(".test.js"));
    const webui = [
        ...units.map(name => ["webui::" + name.slice(0, -8), node, ["tests/webui/" + name], ""]),
        ["ui-dom", node, ["tests/test_ui_dom.js"], ""],
        ["ui-browser", node, ["tests/test_ui_browser.js"], browser ? "" : "pass --browser"],
    ];
    if (blocks.length) {
        const checks = [];
        for (const block of blocks) {
            // The browser test is optional: without --browser it was not asked for.
            if (block === "webui") { checks.push(...webui.filter(check => !check[3])); continue; }
            if (block === "launchers") { checks.push(launchers(linux)); continue; }
            const {check, error} = /^(webui|shell)::/.test(block) ? fileCheck(block, linux) : crateCheck(block, linux);
            if (error) return {error};
            checks.push(check);
        }
        return {checks, explicit:true};
    }
    const needsLinux = linux ? "" : "needs Linux";
    return {explicit:false, checks:[
        ["format", "cargo", ["fmt", "--all", "--", "--check"], ""],
        ["rust", "cargo", ["test", "--locked", "--workspace"], ""],
        ["linux-typecheck", "cargo", ["check", "--locked", "--workspace", "--all-targets", "--target", linuxTarget],
            linux ? "covered by rust" : hasLinuxTarget ? "" : "rustup target add " + linuxTarget],
        ["runner", node, ["tests/test_runner.js"], ""],
        ...webui,
        launchers(linux),
        ["shell", "bash", ["tests/shell/run.sh"], needsLinux],
        ["manage-dispatch", "bash", ["tests/test_manage_dispatch.sh"], needsLinux],
        ["helper-build", "cargo", ["build", "--locked", "-p", "rsk-helper", "--target-dir", "target"], needsLinux],
        ["pki", "bash", ["tests/test_pki.sh", "target/debug/rsk-helper"], needsLinux],
    ]};
}

/** 1 for a failure, 2 when a block asked for by name did not run. */
function exitCode(results, explicit) {
    if (results.some(r => r[1] === "FAIL")) return 1;
    return explicit && results.some(r => r[1] === "NOT_RUN") ? 2 : 0;
}

/** Cargo also succeeds when a filter matches nothing. */
const ranTests = output => /test result: ok\. [1-9]\d* passed/.test(output);

/** A counted check's output is read back, however long it is. */
const spawnOptions = (cwd, counted) =>
    ({cwd, stdio:["inherit", counted ? "pipe" : "inherit", "inherit"], encoding:"utf8", maxBuffer:1 << 28});

module.exports = {plan, exitCode, ranTests, spawnOptions, root, linuxTarget};

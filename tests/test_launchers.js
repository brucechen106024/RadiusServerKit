// What the Windows launchers run, pass on and return. Every tool they call is a stand-in.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const {spawnSync} = require("node:child_process");

const root = path.resolve(__dirname, "..");
const temp = fs.mkdtempSync(path.join(os.tmpdir(), "rsk-launchers-"));
process.on("exit", () => fs.rmSync(temp, {recursive:true, force:true}));

// One program plays every tool: it logs its name and arguments and returns what FAKE_EXIT says.
const source = path.join(temp, "fake.rs");
fs.writeFileSync(source, String.raw`
use std::{env, fs, io::Write, process::exit};
fn main() {
    let name = env::current_exe().unwrap().file_stem().unwrap().to_string_lossy().to_lowercase();
    let args: Vec<String> = env::args().skip(1).collect();
    let mut log = fs::OpenOptions::new().create(true).append(true).open(env::var("FAKE_LOG").unwrap()).unwrap();
    writeln!(log, "{}\t{}", name, args.join("\t")).unwrap();
    if let Some(at) = args.iter().position(|a| a == "-cf") {
        fs::write(&args[at + 1], b"archive").unwrap();
    }
    let call = format!("{} {}", name, args.join(" "));
    for rule in env::var("FAKE_EXIT").unwrap_or_default().split(';') {
        if let Some((prefix, code)) = rule.split_once('=') {
            if call.starts_with(prefix) {
                exit(code.parse().unwrap());
            }
        }
    }
}
`);
const fake = path.join(temp, "fake.exe");
const compiled = spawnSync("rustc", ["--edition", "2021", "-o", fake, source], {encoding:"utf8"});
assert.equal(compiled.status, 0, compiled.stderr || String(compiled.error));

const launchers = fs.readdirSync(root).filter(name => name.endsWith(".bat"));
let count = 0;

/** A project holding copies of the launchers, with stand-ins for everything they call. */
function project({tools = ["cargo", "rustc", "ssh", "ssh-keygen", "ssh-keyscan", "sftp", "tar", "node"],
                  built = true, lock = true} = {}) {
    const base = path.join(temp, "case" + ++count);
    const dir = path.join(base, "project");
    const bin = path.join(base, "tools");
    const system = path.join(base, "windows", "System32");
    for (const each of [dir, bin, system, path.join(dir, "target", "release")]) fs.mkdirSync(each, {recursive:true});
    for (const name of launchers) fs.copyFileSync(path.join(root, name), path.join(dir, name));
    fs.writeFileSync(path.join(dir, "VERSION"), "9.9.9\n");
    if (lock) fs.writeFileSync(path.join(dir, "Cargo.lock"), "");
    for (const tool of tools) fs.copyFileSync(fake, path.join(bin, tool + ".exe"));
    fs.copyFileSync(fake, path.join(system, "tar.exe"));
    fs.copyFileSync(fake, path.join(dir, "target", "release", "radiusctl.exe"));
    if (built) {
        fs.mkdirSync(path.join(dir, "bin", "windows"), {recursive:true});
        fs.copyFileSync(fake, path.join(dir, "bin", "windows", "radiusctl.exe"));
    }
    const log = path.join(base, "calls.log");
    const real = process.env.SystemRoot;
    /** Runs one launcher; `calls` lists the tools it ran, in order. */
    function run(name, args = "", exits = "") {
        fs.rmSync(log, {force:true});
        const env = Object.fromEntries(Object.entries(process.env).filter(([key]) => !/^(path|systemroot)$/i.test(key)));
        // The packaging launchers call tar by its place under SystemRoot.
        Object.assign(env, {PATH:bin + ";" + path.join(real, "System32"), SystemRoot:path.join(base, "windows"),
                            FAKE_LOG:log, FAKE_EXIT:exits});
        const result = spawnSync(process.env.ComSpec, ["/d", "/s", "/c", `""${path.join(dir, name)}" ${args}"`],
            {cwd:base, env, encoding:"utf8", windowsVerbatimArguments:true, timeout:60000});
        const calls = fs.existsSync(log)
            ? fs.readFileSync(log, "utf8").trim().split("\n").map(line => line.split("\t").filter(Boolean)) : [];
        return {status:result.status, output:result.stdout + result.stderr, calls};
    }
    return {base, dir, run};
}

// Each of these is radiusctl with a fixed action.
const actions = {connect:"connect", deploy:"deploy", status:"status", test:"test", update:"update",
    rollback:"rollback", repair:"repair", reset:"reset", uninstall:"uninstall", open_webui:"webui",
    open_studio:"webui", provision:"provision"};
const others = ["radius", "bootstrap", "build_release", "verify", "accept_remote", "package_product", "package_source"];
assert.deepEqual(launchers.map(name => name.slice(0, -4)).sort(), [...Object.keys(actions), ...others].sort(),
    "a launcher was added or removed without its test");

const plain = project();
for (const [launcher, action] of Object.entries(actions)) {
    const result = plain.run(launcher + ".bat", '--host "a b" "x&y"', "radiusctl=7");
    assert.deepEqual(result.calls, [["radiusctl", action, "--host", "a b", "x&y"]], launcher);
    assert.equal(result.status, 7, launcher);
}
console.log("PASS: fixed actions pass arguments and exit codes through");

const unbuilt = project({built:false}).run("radius.bat", "status");
assert.equal(unbuilt.status, 2, unbuilt.output);
assert.match(unbuilt.output, /build_release\.bat/);
assert.deepEqual(unbuilt.calls, []);

assert.equal(plain.run("bootstrap.bat").status, 0);
const noCargo = project({tools:["rustc", "ssh", "ssh-keygen", "ssh-keyscan", "sftp", "tar"]}).run("bootstrap.bat");
assert.equal(noCargo.status, 2, noCargo.output);
assert.match(noCargo.output, /BLOCKED: cargo/);
assert.deepEqual(noCargo.calls, []);
console.log("PASS: a missing tool or build stops the launcher");

const versions = [["cargo", "--version"], ["rustc", "--version"]];
const built = project({built:false});
const local = built.run("build_release.bat");
assert.equal(local.status, 0, local.output);
assert.deepEqual(local.calls, [...versions, ["cargo", "build", "--locked", "--release", "-p", "radiusctl"]]);
assert.ok(fs.existsSync(path.join(built.dir, "bin", "windows", "radiusctl.exe")));
const all = built.run("build_release.bat", "--all");
assert.equal(all.status, 0, all.output);
assert.deepEqual(all.calls.at(-1), ["radiusctl", "build-linux", "--confirm"]);
assert.equal(built.run("build_release.bat", "--all", "radiusctl build-linux=5").status, 1);
const broken = project({built:false});
assert.equal(broken.run("build_release.bat", "--all", "cargo build=4").status, 4);
assert.ok(!fs.existsSync(path.join(broken.dir, "bin", "windows", "radiusctl.exe")));
assert.equal(project({lock:false}).run("build_release.bat").status, 2);
console.log("PASS: the build stops at the first failure");

const checked = plain.run("verify.bat", "rsk-ssh", "node=3");
assert.deepEqual(checked.calls.at(-1), ["node", "tests\\run.js", "rsk-ssh"]);
assert.equal(checked.status, 3);
const without = project({tools:["cargo", "rustc", "ssh", "ssh-keygen", "ssh-keyscan", "sftp", "tar"]});
const all_rust = without.run("verify.bat");
assert.deepEqual(all_rust.calls.at(-1), ["cargo", "test", "--locked", "--workspace"]);
assert.match(all_rust.output, /NOT_RUN/);
assert.equal(without.run("verify.bat", "", "cargo test=6").status, 6);
const asked = without.run("verify.bat", "webui");
assert.equal(asked.status, 2, asked.output);
assert.deepEqual(asked.calls, versions);
assert.equal(project({lock:false}).run("verify.bat").status, 2);
console.log("PASS: verification reports what it did not run");

const suite = ["check", "status", "lab-preflight", "lab-direct", "lab-wired"]
    .map(action => ["radiusctl", action, "--confirm", "--interactive"]);
const report = ["radiusctl", "report"];
const accepted = plain.run("accept_remote.bat");
assert.equal(accepted.status, 0, accepted.output);
assert.deepEqual(accepted.calls, [...suite, report]);
const partly = plain.run("accept_remote.bat", "", "radiusctl status=1");
assert.equal(partly.status, 1);
assert.deepEqual(partly.calls, [...suite, report], "a failure does not skip the rest");
assert.equal(plain.run("accept_remote.bat", "", "radiusctl report=1").status, 1);
assert.deepEqual(plain.run("accept_remote.bat", "--full").calls,
    [...suite, ["radiusctl", "lab-wireless", "--confirm", "--interactive"], report]);
console.log("PASS: remote acceptance runs every step and fails if one does");

for (const [launcher, kind] of [["package_product.bat", "product"], ["package_source.bat", "source"]]) {
    const packaged = project();
    const out = path.join(packaged.base, "RadiusServerKit-v9.9.9-Rust-" + kind + ".zip");
    const pending = out.replace(".zip", "-pending.zip");
    assert.equal(packaged.run(launcher, "", "tar=2").status, 1, launcher);
    assert.ok(!fs.existsSync(out) && !fs.existsSync(pending), launcher + " keeps nothing from a failed archive");
    const done = packaged.run(launcher);
    assert.equal(done.status, 0, done.output);
    assert.ok(fs.existsSync(out) && !fs.existsSync(pending), launcher);
    const tar = done.calls.find(call => call[0] === "tar");
    for (const secret of ["target.json", "targets.json", "*.key", "*.pem", "*.pcap", "*.p12"])
        assert.ok(tar.includes("--exclude=" + secret), launcher + " must exclude " + secret);
}
const unverified = project();
assert.equal(unverified.run("package_product.bat", "", "radiusctl verify-release=3").status, 3);
assert.ok(!unverified.run("package_product.bat", "", "radiusctl verify-release=3").calls.some(call => call[0] === "tar"));
console.log("PASS: packaging excludes secrets and leaves nothing half made");

// Shared dev-only fixtures for the WebUI tests.
const fs = require("node:fs");
const path = require("node:path");

const webui = path.resolve(__dirname, "../../webui");
const source = name => fs.readFileSync(path.join(webui, name), "utf8");
// rsk-core::ui decides which scripts make up the page, and in which order.
const bundled = () => [...fs.readFileSync(path.resolve(webui, "../crates/rsk-core/src/ui.rs"), "utf8")
    .matchAll(/include_str!\("\.\.\/\.\.\/\.\.\/webui\/js\/(\w+)\.js"\)/g)].map(m => m[1]);
/** The named blocks of webui/js as one script; every bundled one by default. */
const scripts = (...names) => (names.length ? names : bundled()).map(name => source("js/" + name + ".js")).join("");
const profile = (host, letter) => ({host, username:"lab", port:22, fingerprint:"SHA256:" + letter.repeat(43)});
const build = profile("192.0.2.1", "A");
const deploy = profile("192.0.2.2", "B");
const operation = (action, role, confirmation, privileged) => ({action, role, confirmation, privileged});
const controllerConfig = {
    mode:"controller", version:"fixture", token:"test-token", profiles:{build, deploy},
    operations:[
        operation("check", "deploy", false, false),
        operation("build-linux", "build", true, false),
        operation("deploy", "deploy", true, true),
        operation("status", "deploy", false, false),
    ],
};
// The wording differs from the server's on purpose: the UI must go by the code.
const staleTarget = {code:"target_changed", error:"Profile no longer matches"};

/** The controller's job API: set `state`, `stale` or `down`; `posts` records what was sent. */
function jobApi() {
    const api = {job:{state:"idle"}, stale:false, down:false, posts:[],
        handle(method, body) {
            if (method === "POST") {
                api.posts.push(JSON.parse(body));
                if (api.stale) return [409, staleTarget];
                api.job = {state:"running"};
                return [202, api.job];
            }
            return api.down ? [503, {}] : [200, api.job];
        }};
    return api;
}
const installSteps = ["verify", "enroll", "check", "deploy", "status", "lab-setup", "lab-preflight", "test", "status"];
/** An install job as GET /api/job reports it; `marks` is one letter per step: p, r, d or f. */
function installJob(state, marks = "ppppppppp", extra = {}) {
    const status = {p:"pending", r:"running", d:"done", f:"failed"};
    return {state, operation:"install", warnings:[],
        steps:installSteps.map((name, i) => ({name, status:status[marks[i]]})), ...extra};
}
const hostFingerprint = "SHA256:" + "C".repeat(43);
const webPassword = "first-web-password";
const installed = {general:true, address:"https://192.0.2.7", first:true};

/** jobApi with the installation routes: `fingerprints` and `installs` record what was sent. */
function installApi() {
    const api = jobApi(), jobs = api.handle;
    Object.assign(api, {fingerprints:[], installs:[], refusal:null,
        handle(method, body, url = "/api/job") {
            if (url === "/api/fingerprint") {
                api.fingerprints.push(JSON.parse(body));
                return api.refusal || [200, {fingerprint:hostFingerprint}];
            }
            if (url === "/api/install") {
                api.installs.push(JSON.parse(body));
                if (api.refusal) return api.refusal;
                api.job = installJob("running");
                return [202, {state:"running"}];
            }
            return jobs(method, body);
        }});
    return api;
}
// The server page in general mode, in the order rsk-core::ui lists the operations.
const generalConfig = {mode:"server", version:"fixture",
    operations:["lab-setup", "test", "rollback", "repair"].map(action => ({action}))};
const job = (state, action = null, output = "") => ({state, action, exit_code:null, output});

/** The server's job API: set `job`, `refuse` (a status for every request) or `down`. */
function maintenanceApi() {
    const api = {job:job("idle"), refuse:0, down:false, labReady:true, posts:[], polls:0,
        handle(method, url, body) {
            if (method === "GET" && url === "/api/job") api.polls++;
            if (api.down) return [502, {}];
            if (api.refuse) return [api.refuse, {error:"refused"}];
            if (url === "/api/status") return [200, {...serverStatus, lab_ready:api.labReady}];
            if (url === "/api/reports") return [200, serverReports];
            if (method === "POST") {
                api.posts.push(JSON.parse(body));
                // As the server does: a job already running is answered instead of a new one.
                if (!["running", "overdue"].includes(api.job.state)) api.job = job("running", JSON.parse(body).action);
            }
            return [200, api.job];
        }};
    return api;
}
const serverStatus = {version:"fixture", mode:"Authenticated HTTPS tunnel",
    services:{"rsk-radius":"active", mariadb:"inactive"}, capabilities:{tools:{hostapd:true, eapoltest:false}},
    limitations:["Read-only"]};
// The detail holds markup: the page must show it as text.
const serverReports = [{run_id:"0123456789ab", mode:"wired", status:"PASS",
    cases:[{name:"fixture", detail:"<img src=x onerror=alert(1)>"}]}];

// Same substitution as rsk-core::ui.
const renderPage = config => source("index.html")
    .replace("__RSK_STYLE__", source("styles.css"))
    .replace("__RSK_SCRIPT__", scripts())
    .replace("__RSK_CONFIG__", JSON.stringify(config).replaceAll("<", "\\u003c"));

module.exports = {source, scripts, bundled, build, deploy, controllerConfig, staleTarget, jobApi, serverStatus, serverReports, generalConfig, job, maintenanceApi, renderPage, installJob, installApi, hostFingerprint, webPassword, installed};

const {finish} = require("../support/async");
const assert = require("node:assert/strict");
const {source, scripts, deploy, controllerConfig, installJob, installApi, hostFingerprint, webPassword, installed} =
    require("../support/ui_fixtures");
const {page, reply, tick} = require("../support/dom");

/** The controller page over the fake API. `hold` delays the next answer of a path until released. */
async function open(api = installApi(), config = controllerConfig) {
    const requests = [], held = {};
    const ui = page(scripts("common", "policy", "install", "controller"), structuredClone(config), async (url, options) => {
        requests.push([options.method || "GET", url, options.headers]);
        // The answer is what the server said when asked, however late it arrives.
        const answer = reply(...api.handle(options.method || "GET", options.body, url));
        if (held[url]) await held[url].shift();
        return answer;
    });
    const hold = url => {
        let release;
        (held[url] ||= []).push(new Promise(resolve => { release = resolve; }));
        return release;
    };
    ui.run("controller()");
    await tick();
    const id = name => ui.id("install-" + name);
    const type = (name, value) => { id(name).value = value; id(name).oninput(); };
    const tickBox = name => { id(name).checked = true; id(name).onchange(); };
    /** Fills the form, reads the fingerprint and ticks both boxes. */
    async function ready(password = "ssh-secret") {
        type("host", "192.0.2.7");
        type("username", "admin");
        type("password", password);
        await id("fetch").onclick();
        tickBox("matched");
        tickBox("confirm");
    }
    const poll = async job => { if (job) api.job = job; await ui.poll(); await tick(); };
    const steps = () => id("steps").children.map(li => li.textContent);
    return {ui, api, id, type, tickBox, ready, poll, steps, requests, hold};
}

finish(async () => {
    // The fields start from the enrolled server, or empty with the usual port.
    let p = await open();
    assert.deepEqual(["host", "port", "username", "password", "mode"].map(n => p.id(n).value),
        [deploy.host, "22", deploy.username, "", "auto"]);
    const fresh = await open(installApi(), {...controllerConfig, profiles:{}});
    assert.deepEqual(["host", "port", "username"].map(n => fresh.id(n).value), ["", "22", ""]);
    assert.equal(fresh.id("fetch").disabled, true);
    for (const name of ["progress", "result", "identity", "message"]) assert.equal(p.id(name).hidden, true, name);

    // Nothing can be installed before the fingerprint is read and both boxes are ticked.
    p.type("host", " 192.0.2.7 ");
    p.type("username", "admin");
    p.type("password", "ssh-secret");
    assert.equal(p.id("start").disabled, true);
    assert.equal(p.id("matched").disabled, true);
    await p.id("fetch").onclick();
    assert.deepEqual(p.api.fingerprints, [{host:"192.0.2.7", port:22, username:"admin"}]);
    assert.equal(p.requests.at(-1)[2]["X-RSK-Token"], controllerConfig.token);
    assert.equal(p.id("fingerprint").textContent, hostFingerprint);
    assert.equal(p.id("identity").hidden, false);
    assert.equal(p.id("start").disabled, true);
    p.tickBox("matched");
    assert.equal(p.id("start").disabled, true);
    p.tickBox("confirm");
    assert.equal(p.id("start").disabled, false);
    assert.equal(p.id("hint").textContent, "");

    // Any changed field takes back the fingerprint and both ticks.
    for (const [name, value] of [["host", "192.0.2.8"], ["port", "2222"], ["username", "root"], ["password", "x"], ["mode", "general"]]) {
        await p.ready();
        p.type(name, value);
        assert.equal(p.id("fingerprint").textContent, "", name);
        assert.equal(p.id("matched").checked, false, name);
        assert.equal(p.id("confirm").checked, false, name);
        assert.equal(p.id("start").disabled, true, name);
    }

    // A fingerprint that arrives after a change belongs to another server: it is dropped.
    const late = p.hold("/api/fingerprint");
    p.type("host", "192.0.2.7");
    const reading = p.id("fetch").onclick();
    assert.equal(p.id("fetch").disabled, true);
    p.type("host", "192.0.2.9");
    late();
    await reading;
    assert.equal(p.id("fingerprint").textContent, "");
    assert.equal(p.id("identity").hidden, true);

    // The reason a fingerprint cannot be read is shown until something changes.
    p.api.refusal = [400, {error:"Could not read the SSH host key"}];
    await p.id("fetch").onclick();
    assert.equal(p.id("message").textContent, "Could not read the SSH host key");
    assert.equal(p.id("message").hidden, false);
    p.type("host", "192.0.2.7");
    assert.equal(p.id("message").hidden, true);
    p.api.refusal = null;

    // What is sent, and the password does not stay in the field.
    p.type("port", "2222");
    p.type("mode", "general");
    await p.ready();
    const answer = p.hold("/api/install");
    const sending = p.id("start").onclick();
    assert.equal(p.id("password").value, "");
    assert.equal(p.id("start").disabled, true);
    // The next attempt reads the fingerprint again.
    assert.equal(p.id("identity").hidden, true);
    assert.equal(p.id("fingerprint").textContent, "");
    void p.id("start").onclick();
    answer();
    await sending;
    await tick();
    assert.deepEqual(p.api.installs, [{host:"192.0.2.7", port:2222, username:"admin", password:"ssh-secret",
        mode:"general", fingerprint:hostFingerprint, confirm:true}]);
    assert.equal(p.requests.find(r => r[1] === "/api/install")[2]["X-RSK-Token"], controllerConfig.token);
    assert.equal(p.id("matched").checked, false);
    assert.equal(p.id("confirm").checked, false);
    assert.equal(p.id("start").disabled, true);
    assert.equal(p.ui.id("start").disabled, true);

    // The nine steps follow the job, and the server it enrolled becomes the reviewed target.
    const target = {host:"192.0.2.7", port:2222, username:"admin", fingerprint:hostFingerprint};
    p.ui.id("confirm").checked = true;
    await p.poll(installJob("running", "dddddrppp", {target, warnings:["WARNING: half done"]}));
    assert.equal(p.id("progress").hidden, false);
    assert.equal(p.steps().length, 9);
    assert.match(p.steps()[0], /verify.*Done/);
    assert.match(p.steps()[4], /status.*Done/);
    assert.match(p.steps()[5], /lab-setup.*Running/);
    assert.match(p.steps()[8], /status.*Waiting/);
    assert.deepEqual(p.id("steps").children.map(li => li.className),
        ["done", "done", "done", "done", "done", "running", "pending", "pending", "pending"]);
    assert.match(p.id("warnings").textContent, /half done/);
    assert.match(p.ui.id("target").textContent, /admin@192\.0\.2\.7:2222/);
    assert.equal(p.ui.id("confirm").checked, false);
    assert.equal(p.id("result").hidden, true);

    // The initial password has its own box, never the output, and stays once it has been given out.
    await p.poll(installJob("running", "ddddddddr", {access:{...installed, password:webPassword}}));
    assert.equal(p.id("result").hidden, false);
    assert.equal(p.id("web").hidden, false);
    assert.equal(p.id("tunnel").hidden, true);
    assert.equal(p.id("address").textContent, installed.address);
    assert.equal(p.id("address").href, installed.address);
    assert.equal(p.id("secret").hidden, false);
    assert.equal(p.id("secret-value").textContent, webPassword);
    assert.equal(p.id("lookup").hidden, true);
    assert.equal(p.id("existing").hidden, true);
    assert.match(p.ui.id("output").textContent, /"operation": "install"/);
    assert.doesNotMatch(p.ui.id("output").textContent, /first-web-password|"access"/);
    await p.ui.id("copy").onclick();
    assert.doesNotMatch(p.ui.clipboard.text, /first-web-password/);
    await p.poll(installJob("done", "ddddddddd", {access:installed}));
    assert.equal(p.id("secret-value").textContent, webPassword);
    assert.equal(p.id("lookup").hidden, true);
    assert.match(p.id("state").textContent, /finished/i);
    // An operation run afterwards replaces the job, not what was shown.
    await p.poll({state:"done", result:{exit_code:0}});
    assert.equal(p.id("secret-value").textContent, webPassword);
    assert.equal(p.id("result").hidden, false);
    // Running the installation again on that server is not a first one: the password stays.
    await p.ready();
    await p.id("start").onclick();
    await p.poll(installJob("running", "dddrppppp"));
    assert.equal(p.id("secret-value").textContent, webPassword);
    await p.poll(installJob("done", "ddddddddd", {access:{...installed, first:false}}));
    assert.equal(p.id("secret-value").textContent, webPassword);

    // A reloaded page sees the progress, and only says where to look the password up.
    const reloaded = installApi();
    reloaded.job = installJob("done", "ddddddddd", {access:installed});
    p = await open(reloaded);
    assert.equal(p.steps().length, 9);
    assert.equal(p.id("secret").hidden, true);
    assert.equal(p.id("secret-value").textContent, "");
    assert.equal(p.id("lookup").hidden, false);

    // Not a first installation: the password already chosen still applies.
    await p.poll(installJob("done", "ddddddddd", {access:{...installed, address:"https://192.0.2.8", first:false}}));
    assert.equal(p.id("secret").hidden, true);
    assert.equal(p.id("lookup").hidden, true);
    assert.equal(p.id("existing").hidden, false);

    // Developer mode: no address and no password, only the tunnel and the look-up.
    await p.poll(installJob("done", "ddddddddd", {access:{general:false, address:"https://192.0.2.9", first:true}}));
    assert.equal(p.id("web").hidden, true);
    assert.equal(p.id("tunnel").hidden, false);
    assert.equal(p.id("lookup").hidden, false);
    assert.equal(p.id("address").textContent, "");

    // A failure marks the step, leaves the rest as not run and says why.
    await p.poll(installJob("failed", "dddfppppp", {error:"Stopped at deploy.",
        result:{exit_code:3, stdout:"broke", stderr:""}}));
    assert.match(p.steps()[3], /deploy.*Failed/);
    assert.match(p.steps()[4], /status.*Not run/);
    assert.match(p.id("state").textContent, /failed/i);
    assert.equal(p.id("error").textContent, "Stopped at deploy.");
    assert.equal(p.id("result").hidden, true);
    assert.match(p.ui.id("output").textContent, /broke/);

    // The password arrives in exactly one answer: one that is otherwise out of date still counts.
    p = await open();
    const slow = p.hold("/api/job");
    p.api.job = installJob("done", "ddddddddd", {access:{...installed, password:webPassword}});
    const polling = p.ui.poll();
    p.ui.id("action").value = "status";
    p.ui.id("action").onchange();
    await p.ui.id("start").onclick();
    slow();
    await polling;
    await tick();
    assert.equal(p.id("secret-value").textContent, webPassword);
    assert.doesNotMatch(p.ui.id("output").textContent, /first-web-password/);

    // A refused installation says why; one whose outcome is unknown waits for the job.
    p = await open();
    await p.ready();
    p.api.refusal = [409, {error:"Operation already running"}];
    await p.id("start").onclick();
    assert.equal(p.id("message").textContent, "Operation already running");
    p.api.refusal = null;
    await p.ready();
    p.api.handle = () => { throw Error("offline"); };
    await p.id("start").onclick();
    await tick();
    assert.match(p.id("message").textContent, /may have started/);
    assert.equal(p.id("password").value, "");
    assert.equal(p.id("start").disabled, true);

    // What the server and this computer have to run is written on the page.
    const html = source("index.html");
    for (const command of ["ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub", "radius.bat tunnel",
        "sudo cat /etc/radiusserverkit/admin-initial-password"]) assert.ok(html.includes(command), command);
    console.log("PASS: webui install");
});

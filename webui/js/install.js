// The installation section of the local page. controller.js polls the job and hands it over:
// a second poller would take the initial password, which the server gives out only once.
const INSTALL_TEXT = {
    reading:"Reading the fingerprint…",
    refused:"The server did not accept the request.",
    noFingerprint:"No answer from the local controller. Check that its window is still open, then try again.",
    unknown:"No answer from the local controller, so the installation may have started. Wait for the status before pressing Install again.",
    state:{running:"Installing…", done:"Installation finished", failed:"Installation failed"},
    failedHelp:"Details are in Operation output below. Fix the cause, then press Install again.",
    step:{
        verify:"Check the files on this computer", enroll:"Sign in and register this computer's key",
        check:"Check the server", deploy:"Install the software", status:"Check the services",
        "lab-setup":"Install the test tools", "lab-preflight":"Check that tests can run", test:"Run the sign-in tests",
    },
    status:{pending:"Waiting", running:"Running", done:"Done", failed:"Failed", skipped:"Not run"},
};
/** `started(accepted)` is told after a request that may have started a job. */
function installPanel(headers, started) {
    const fields = ["host", "port", "username", "password", "mode"];
    const node = name => $("install-" + name);
    const profile = config.profiles.deploy;
    node("host").value = profile?.host || "";
    node("port").value = String(profile?.port || 22);
    node("username").value = profile?.username || "";
    node("password").value = "";
    node("mode").value = "auto";
    // `edits` counts changes: an answer about what the fields held before is dropped.
    let fingerprint = "", edits = 0, reading = false, sending = false, locked = false, connected = false;
    // What is known about the installed server; `renewed`: an installation was started since.
    let access = null, renewed = false;
    const form = () => ({host:node("host").value.trim(), port:Number(node("port").value),
        username:node("username").value.trim(), password:node("password").value, mode:node("mode").value});
    function reveal(name, visible) { node(name).hidden = !visible; }
    function say(text) {
        node("message").textContent = text;
        reveal("message", Boolean(text));
    }
    function untick() {
        node("matched").checked = false;
        node("confirm").checked = false;
    }
    function render() {
        const state = installState({form:form(), fingerprint, matched:node("matched").checked,
            confirmed:node("confirm").checked, connected, busy:locked || sending});
        node("fetch").disabled = reading || state.fetchDisabled;
        node("start").disabled = state.startDisabled;
        node("hint").textContent = state.hint;
        node("matched").disabled = node("confirm").disabled = !fingerprint;
        node("fingerprint").textContent = fingerprint;
        reveal("identity", Boolean(fingerprint));
    }
    function changed() {
        edits++;
        fingerprint = "";
        untick();
        say("");
        render();
    }
    /** {ok, data} of a POST; throws when there is no answer. */
    async function post(url, body) {
        const response = await fetch(url, {method:"POST", headers, body:JSON.stringify(body), cache:"no-store"});
        return {ok:response.ok, data:await response.json()};
    }
    node("fetch").onclick = async () => {
        if (node("fetch").disabled) return;
        changed();
        const asked = edits, {host, port, username} = form();
        reading = true;
        say(INSTALL_TEXT.reading);
        render();
        try {
            const {ok, data} = await post("/api/fingerprint", {host, port, username});
            if (asked === edits) {
                if (ok) fingerprint = data.fingerprint;
                say(ok ? "" : data.error || INSTALL_TEXT.refused);
            }
        } catch (error) {
            if (asked === edits) say(INSTALL_TEXT.noFingerprint);
        } finally { reading = false; render(); }
    };
    node("start").onclick = async () => {
        if (node("start").disabled) return;
        const body = {...form(), fingerprint, confirm:true};
        node("password").value = "";
        sending = true;
        // Also clears the fingerprint and the ticks: the next attempt reads it again.
        changed();
        try {
            const {ok, data} = await post("/api/install", body);
            if (ok) {
                renewed = true;
                started(true);
            } else say(data.error || INSTALL_TEXT.refused);
        } catch (error) {
            say(INSTALL_TEXT.unknown);
            started(false);
        } finally {
            body.password = "";
            sending = false;
            render();
        }
    };
    function progress(job) {
        const over = job.state !== "running";
        reveal("progress", true);
        node("state").textContent = INSTALL_TEXT.state[job.state] || job.state;
        // By position: "status" comes twice.
        node("steps").replaceChildren(...job.steps.map(({name, status}) => {
            const shown = over && status === "pending" ? "skipped" : status;
            return el("li", (INSTALL_TEXT.step[name] || name) + " (" + name + "): " + INSTALL_TEXT.status[shown], status);
        }));
        node("warnings").replaceChildren(...job.warnings.map(line => el("li", line)));
        node("error").textContent = job.error || "";
        reveal("error", Boolean(job.error));
        node("failed-help").textContent = INSTALL_TEXT.failedHelp;
        reveal("failed-help", job.state === "failed");
    }
    function result(job) {
        if (job.access) {
            // The password comes once, so it is kept while the same server is shown.
            const kept = access?.address === job.access.address && !(renewed && job.access.first)
                ? access.password : undefined;
            access = {...job.access, password:job.access.password ?? kept};
            renewed = false;
        }
        const visible = Boolean(access && (job.access || access.password));
        reveal("result", visible);
        if (!visible) return;
        const {general, address, first, password} = access;
        reveal("web", general);
        node("address").textContent = general ? address : "";
        node("address").href = general ? address : "";
        reveal("tunnel", !general);
        reveal("secret", general && Boolean(password));
        node("secret-value").textContent = general && password ? password : "";
        reveal("existing", general && !first && !password);
        reveal("lookup", !general || (first && !password));
    }
    function show(job) {
        if (job.operation !== "install") return;
        progress(job);
        result(job);
    }
    function busy(flag, online = true) {
        locked = flag;
        connected = online;
        render();
    }
    for (const name of fields) node(name).oninput = changed;
    node("matched").onchange = node("confirm").onchange = render;
    for (const name of ["message", "progress", "result"]) reveal(name, false);
    render();
    return {show, busy};
}

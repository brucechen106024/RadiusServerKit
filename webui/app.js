"use strict";
const $ = id => document.getElementById(id);
const config = JSON.parse($("rsk-config").textContent);
const showNotice = message => {
    $("notice").textContent = message;
    $("notice").hidden = !message;
};
function mount(template, title, context, description, mode) {
    $("workspace").replaceChildren($(template).content.cloneNode(true));
    $("page-title").textContent = title;
    $("context").textContent = context;
    $("description").textContent = description;
    $("mode-badge").textContent = mode + " · " + config.version;
    document.title = "RadiusServerKit · " + title;
}
function el(tag, text, cls) {
    const node = document.createElement(tag);
    if (text !== undefined) node.textContent = text;
    if (cls) node.className = cls;
    return node;
}
async function getJson(url, options) {
    const response = await fetch(url, options);
    if (!response.ok) throw Error("Request failed (" + response.status + ")");
    return response.json();
}
function controller() {
    mount("controller-template", "Deployment console", "Windows controller",
        "Manage Ubuntu releases and virtual 802.1X labs over verified SSH.", "Local controller");
    const headers = {"Content-Type":"application/json", "X-RSK-Token":config.token};
    const operations = new Map(config.operations.map(op => [op.action, op]));
    for (const op of operations.values()) {
        const option = el("option", op.action);
        option.value = op.action;
        $("action").append(option);
    }
    let busy = false, submitting = false, profileInvalid = false, connected = false, polling = false, statusFailed = false, generation = 0, showJobOutput = true;
    const selected = () => operations.get($("action").value);
    const target = () => config.profiles[selected()?.role];
    function render() {
        const op = selected(), t = target(), locked = busy || submitting;
        $("target-role").textContent = op?.role === "build" ? "Build profile" : "Deploy profile";
        $("target").textContent = t ? t.username + "@" + t.host + ":" + t.port : "Not enrolled";
        $("fingerprint").textContent = profileInvalid ? "Profile changed. Refresh and review it." : (t?.fingerprint || "");
        $("action").disabled = locked;
        $("refresh").disabled = locked;
        $("sudo").disabled = locked || !op?.privileged;
        $("confirm").disabled = locked || !op?.confirmation;
        $("start").disabled = locked || !connected || profileInvalid || !t || !op || (op.confirmation && !$("confirm").checked);
    }
    function clearConsent() {
        $("confirm").checked = false;
        $("sudo").value = "";
    }
    $("action").onchange = () => { clearConsent(); render(); };
    $("confirm").onchange = render;
    $("refresh").onclick = () => location.reload();
    $("copy").onclick = async () => {
        try {
            await navigator.clipboard.writeText($("output").textContent);
            $("copy").textContent = "Copied";
        } catch (error) { $("copy").textContent = "Copy failed"; }
        setTimeout(() => { $("copy").textContent = "Copy output"; }, 1500);
    };
    async function status() {
        if (polling || submitting) return;
        polling = true;
        const epoch = generation;
        try {
            const j = await getJson("/api/job", {headers, cache:"no-store"});
            if (submitting || epoch !== generation) return;
            connected = true;
            if (statusFailed) { statusFailed = false; showNotice(""); }
            busy = j.state === "running";
            $("state").textContent = j.state || "unknown";
            if (showJobOutput && (j.result || j.error)) $("output").textContent = JSON.stringify(j, null, 2);
        } catch (error) {
            if (epoch !== generation) return;
            connected = false;
            statusFailed = true;
            showNotice("Job status unavailable: " + error.message);
            $("state").textContent = "Disconnected";
        } finally { polling = false; render(); }
    }
    $("start").onclick = async () => {
        if ($("start").disabled) return;
        const op = selected();
        const payload = {action:op.action, confirm:$("confirm").checked,
            reviewed_target:target(), sudo_password:op.privileged ? $("sudo").value : ""};
        clearConsent();
        submitting = true;
        generation++;
        showNotice("");
        render();
        try {
            const response = await fetch("/api/job", {method:"POST", headers, body:JSON.stringify(payload), cache:"no-store"});
            const job = await response.json();
            $("output").textContent = JSON.stringify(job, null, 2);
            if (response.ok) {
                showJobOutput = true;
                busy = true;
                $("state").textContent = "running";
            } else {
                showJobOutput = false;
                if (response.status === 409 && job.error === "Target changed; refresh and review it") profileInvalid = true;
                showNotice(job.error || "Operation rejected");
                connected = false;
            }
        } catch (error) {
            showJobOutput = true;
            connected = false;
            showNotice("Operation result unknown. Checking job status before enabling Run.");
        } finally {
            payload.sudo_password = "";
            submitting = false;
            render();
            void status();
        }
    };
    render();
    void status();
    setInterval(status, 1500);
}
function server() {
    mount("server-template", "System overview", "Ubuntu server",
        "Read-only service health, capabilities and test reports.", "Server · Read-only");
    function tile(name, value, cls) {
        const node = el("div", undefined, "tile");
        node.append(el("div", name, "tile-label"), el("div", value, "value " + cls));
        return node;
    }
    let refreshing = false;
    async function refresh() {
        if (refreshing) return;
        refreshing = true;
        $("refresh").disabled = true;
        try {
            const [s, reports] = await Promise.all([
                getJson("/api/status", {cache:"no-store"}), getJson("/api/reports", {cache:"no-store"})
            ]);
            if (!s.services || !Array.isArray(s.limitations) || !Array.isArray(reports)) throw Error("Unexpected server response");
            $("description").textContent = s.mode || "Read-only server";
            $("services").replaceChildren(...Object.entries(s.services).map(([k,v]) => tile(k,v,v==="active"?"pass":v==="unknown"?"unknown":"fail")));
            $("tools").replaceChildren(...Object.entries(s.capabilities?.tools || {}).map(([k,v]) => tile(k,v?"Available":"Missing",v?"pass":"unknown")));
            $("limits").replaceChildren(...s.limitations.map(x => el("li",x)));
            $("runs").replaceChildren();
            $("detail").replaceChildren();
            for (const run of reports) {
                if (typeof run.run_id !== "string" || !/^[a-fA-F0-9]{12}$/.test(run.run_id) || !Array.isArray(run.cases)) continue;
                const tr = el("tr");
                for (const v of [run.run_id,run.mode,run.status,run.cases.length]) tr.append(el("td",v));
                const td = el("td"), a = el("a","JSON");
                a.href = "/api/report/" + encodeURIComponent(run.run_id);
                td.append(a);
                tr.append(td);
                $("runs").append(tr);
                const d = el("details");
                d.append(el("summary",run.run_id+" · "+run.status),el("pre",JSON.stringify(run.cases,null,2)));
                $("detail").append(d);
            }
            if (!$("runs").children.length) {
                const tr = el("tr"), td = el("td","No test runs recorded");
                td.colSpan = 5;
                tr.append(td);
                $("runs").append(tr);
            }
            showNotice("");
        } catch (error) {
            for (const id of ["services","tools","runs","detail","limits"]) $(id).replaceChildren();
            showNotice("Unable to load service data: " + error.message);
        } finally { refreshing = false; $("refresh").disabled = false; }
    }
    $("refresh").onclick = refresh;
    void refresh();
}
if (config.mode === "controller") controller();
else if (config.mode === "server") server();
else { $("refresh").disabled = true; showNotice("Unsupported UI mode."); }

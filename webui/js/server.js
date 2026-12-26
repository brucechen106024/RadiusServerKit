const ACTION_NAMES = {repair:"修復服務", test:"執行認證測試", "lab-setup":"安裝測試工具", rollback:"回到上一版"};
const JOB_STATES = {idle:"尚未執行", running:"進行中", overdue:"逾時，仍在執行", done:"成功", failed:"失敗"};
/**
 * The maintenance section of general mode. Rust lists the operations and decides what is allowed.
 * `reload` reads the server status again; `refused` is told that the sign-in no longer works.
 */
function maintenancePanel(operations, reload, refused) {
    $("maintenance").replaceChildren($("maintenance-template").content.cloneNode(true));
    const confirmBox = $("maintenance-confirm");
    let job = null, connected = null, tools, submitting = false, polling = false, ended = "", generation = 0;
    // The operation whose job vanished, and whether the shown message is about an unknown state.
    let lost = null, uncertain = false;
    const name = action => ACTION_NAMES[action] || action;
    const busy = j => j?.state === "running" || j?.state === "overdue";
    const buttons = operations.map(({action}) => {
        const button = el("button", name(action));
        button.type = "button";
        button.onclick = () => start(action, button);
        return {action, button};
    });
    $("maintenance-actions").replaceChildren(...buttons.map(b => b.button));
    function say(text, untilRecovered = false) {
        uncertain = untilRecovered;
        $("maintenance-message").textContent = text;
        $("maintenance-message").hidden = !text;
    }
    function render() {
        const hints = new Set();
        for (const {action, button} of buttons) {
            const state = maintenanceState({action, job, confirmed:confirmBox.checked, connected, tools});
            button.disabled = Boolean(submitting || ended || state.startDisabled);
            if (state.hint) hints.add(state.hint);
        }
        confirmBox.disabled = Boolean(submitting || ended || busy(job));
        $("maintenance-hint").textContent = ended || [...hints].join(" ");
        if (!job) return;
        const action = lost ?? job.action;
        const state = lost === null ? JOB_STATES[job.state] || job.state : "結果未知";
        $("maintenance-state").textContent = (action ? name(action) + "：" : "") + state;
        write(lost !== null ? "管理服務或主機可能重新啟動過，無法得知上一個操作的結果。再試一次之前，請先查看上方的服務狀態。"
            : job.output || (busy(job) ? "執行中，完成後顯示輸出。"
                : job.state === "idle" ? "尚未執行任何操作。" : "（沒有輸出）"));
    }
    // Written only on a change, so that a selection and the scroll position stay.
    function write(text) {
        const output = $("maintenance-output");
        if (output.textContent === text) return;
        output.textContent = text;
        output.scrollTop = output.scrollHeight;
    }
    // A tick was meant for what the page showed then.
    function connection(next) {
        if (next !== connected) confirmBox.checked = false;
        connected = next;
    }
    function show(next) {
        const wasBusy = busy(job);
        if (JSON.stringify(next) !== JSON.stringify(job)) {
            confirmBox.checked = false;
            say("");
            // Idle after busy: the job was forgotten, not finished.
            lost = next.state !== "idle" ? null : wasBusy ? job.action : lost;
        }
        job = next;
        // A finished operation may have changed the services and tools.
        if (wasBusy && !busy(next)) void reload();
    }
    function end(status) {
        ended = ended || signInRefusal(status);
        if (ended) {
            refused();
            render();
        }
        return Boolean(ended);
    }
    async function poll() {
        if (polling || submitting || ended) return;
        polling = true;
        const epoch = generation;
        try {
            const next = await getJson("/api/job", {cache:"no-store"});
            if (epoch !== generation) return;
            // Back after an outage, such as the restart of the web service.
            if (connected === false) void reload();
            // Unless the job has changed, which show() notices, the failed start left no trace.
            if (connected === false && uncertain) say("沒有看到這次操作啟動，上面是先前的結果，請再試一次。");
            connection(true);
            show(next);
        } catch (error) {
            if (!end(error.status) && epoch === generation) connection(false);
        } finally { polling = false; render(); }
    }
    async function start(action, button) {
        if (button.disabled) return;
        if (action === "rollback" && !confirm("確定要回到上一版嗎？目前的版本會換回上一個版本。")) return;
        confirmBox.checked = false;
        submitting = true;
        generation++;
        say("");
        render();
        try {
            // Default fetch mode: with "same-origin" and no referrer the browser sends Origin: null.
            const response = await fetch("/api/job", {method:"POST",
                headers:{"Content-Type":"application/json", "X-RSK-Request":"1"},
                body:JSON.stringify({action, confirm:true}), cache:"no-store"});
            if (response.ok) {
                const next = await response.json();
                connection(true);
                show(next);
                // While a job runs the server answers with that one, also with 200.
                if (next.action !== action) say("「" + name(next.action) + "」正在執行，這次的「" + name(action) + "」沒有啟動。");
            } else if (!end(response.status)) {
                // A server error leaves open whether the operation started.
                const unknown = response.status >= 500;
                if (unknown) connection(false);
                say(startRefusal(response.status), unknown);
            }
        } catch (error) {
            connection(false);
            say("無法確認操作是否已啟動，正在重新查詢。", true);
        } finally {
            submitting = false;
            render();
            void poll();
        }
    }
    confirmBox.onchange = render;
    render();
    void poll();
    setInterval(poll, 1500);
    return {end, tools(ready) { tools = ready; render(); }};
}
function server() {
    const operations = config.operations || [];
    mount("server-template", "System overview", "Ubuntu server",
        operations.length ? "Service health, maintenance and test reports." : "Read-only service health, capabilities and test reports.",
        operations.length ? "Server · Maintenance" : "Server · Read-only");
    function tile(name, value, cls) {
        const node = el("div", undefined, "tile");
        node.append(el("div", name, "tile-label"), el("div", value, "value " + cls));
        return node;
    }
    let refreshing = false, again = false, refused = false, panel;
    // Every further request with a refused password counts against the five tries.
    function refuse(status) {
        if (!signInRefusal(status)) return;
        refused = true;
        panel?.end(status);
    }
    async function refresh() {
        if (refused) return;
        // Asked while reading: read once more, what is in flight may be older.
        if (refreshing) { again = true; return; }
        refreshing = true;
        $("refresh").disabled = true;
        try {
            // Unreadable reports must not hide the service states, nor look like an empty list.
            const [s, reports] = await Promise.all([
                getJson("/api/status", {cache:"no-store"}),
                getJson("/api/reports", {cache:"no-store"}).catch(error => { refuse(error.status); return null; })
            ]);
            if (!s.services || !Array.isArray(s.limitations) || (reports !== null && !Array.isArray(reports))) throw Error("Unexpected server response");
            $("description").textContent = s.mode || "Read-only server";
            panel?.tools(s.lab_ready);
            $("services").replaceChildren(...Object.entries(s.services).map(([k,v]) => tile(k,v,serviceClass(v))));
            $("tools").replaceChildren(...Object.entries(s.capabilities?.tools || {}).map(([k,v]) => tile(k,v?"Available":"Missing",v?"pass":"unknown")));
            $("limits").replaceChildren(...s.limitations.map(x => el("li",x)));
            $("runs").replaceChildren();
            $("detail").replaceChildren();
            for (const run of reports || []) {
                if (!validRun(run)) continue;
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
                const tr = el("tr"), td = el("td", reports ? "No test runs recorded" : "Reports unavailable");
                td.colSpan = 5;
                tr.append(td);
                $("runs").append(tr);
            }
            showNotice(reports ? "" : "Unable to load reports from the server");
        } catch (error) {
            for (const id of ["services","tools","runs","detail","limits"]) $(id).replaceChildren();
            showNotice("Unable to load service data: " + error.message);
            refuse(error.status);
        } finally {
            refreshing = false;
            $("refresh").disabled = false;
            if (again) { again = false; void refresh(); }
        }
    }
    // After a refusal only a new page load can ask for the password again.
    $("refresh").onclick = () => refused ? location.reload() : refresh();
    if (operations.length) panel = maintenancePanel(operations, refresh, () => { refused = true; });
    void refresh();
}

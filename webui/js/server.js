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
            // Unreadable reports must not hide the service states, nor look like an empty list.
            const [s, reports] = await Promise.all([
                getJson("/api/status", {cache:"no-store"}),
                getJson("/api/reports", {cache:"no-store"}).catch(() => null)
            ]);
            if (!s.services || !Array.isArray(s.limitations) || (reports !== null && !Array.isArray(reports))) throw Error("Unexpected server response");
            $("description").textContent = s.mode || "Read-only server";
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
        } finally { refreshing = false; $("refresh").disabled = false; }
    }
    $("refresh").onclick = refresh;
    void refresh();
}

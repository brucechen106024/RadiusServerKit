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
    const panel = installPanel(headers, accepted => {
        generation++;
        if (accepted) {
            busy = true;
            showJobOutput = true;
            $("state").textContent = "running";
        } else connected = false;
        render();
        void status();
    });
    const selected = () => operations.get($("action").value);
    const target = () => config.profiles[selected()?.role];
    function render() {
        const op = selected(), t = target(), locked = busy || submitting;
        $("target-role").textContent = op?.role === "build" ? "Build profile" : "Deploy profile";
        $("target").textContent = t ? t.username + "@" + t.host + ":" + t.port : "Not enrolled";
        $("fingerprint").textContent = profileInvalid ? "Profile changed. Refresh and review it." : (t?.fingerprint || "");
        const state = controlState({op, target:t, locked, connected, profileInvalid, confirmed:$("confirm").checked});
        $("action").disabled = state.actionDisabled;
        $("refresh").disabled = state.actionDisabled;
        $("sudo").disabled = state.sudoDisabled;
        $("confirm").disabled = state.confirmDisabled;
        $("start").disabled = state.startDisabled;
        panel.busy(locked, connected);
    }
    function clearConsent() {
        $("confirm").checked = false;
        $("sudo").value = "";
    }
    $("action").onchange = () => { clearConsent(); render(); };
    $("confirm").onchange = render;
    $("refresh").onclick = () => location.reload();
    bindCopy($("copy"), $("output"));
    async function status() {
        if (polling || submitting) return;
        polling = true;
        const epoch = generation;
        try {
            const j = await getJson("/api/job", {headers, cache:"no-store"});
            // The initial password is in this answer only, so it is taken even from a stale one.
            if (j.access?.password) panel.show(j);
            if (submitting || epoch !== generation) return;
            connected = true;
            if (statusFailed) { statusFailed = false; showNotice(""); }
            busy = j.state === "running";
            $("state").textContent = j.state || "unknown";
            // An installation enrolls the server: it is what the next operation is reviewed against.
            if (j.target && JSON.stringify(j.target) !== JSON.stringify(config.profiles.deploy)) {
                config.profiles.deploy = j.target;
                clearConsent();
            }
            panel.show(j);
            // The web sign-in stays in its own box, out of the output and its copy button.
            const {access, ...shown} = j;
            const text = JSON.stringify(shown, null, 2);
            if (showJobOutput && (j.result || j.error || j.operation === "install") && $("output").textContent !== text) {
                $("output").textContent = text;
            }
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
        const payload = jobPayload(op, $("confirm").checked, target(), $("sudo").value);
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
                const refused = rejection(response.status, job);
                if (refused.profileInvalid) profileInvalid = true;
                showNotice(refused.notice);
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

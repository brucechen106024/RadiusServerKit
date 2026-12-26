// Decisions without a DOM; controller.js and server.js apply them.
function controlState({op, target, locked, connected, profileInvalid, confirmed}) {
    return {
        actionDisabled: locked,
        sudoDisabled: locked || !op?.privileged,
        confirmDisabled: locked || !op?.confirmation,
        startDisabled: Boolean(locked || !connected || profileInvalid || !target || !op || (op.confirmation && !confirmed)),
    };
}
function jobPayload(op, confirmed, target, password) {
    return {action:op.action, confirm:confirmed, reviewed_target:target, sudo_password:op.privileged ? password : ""};
}
/** What a refused job request means for the page. */
function rejection(status, job) {
    return {profileInvalid:status === 409 && job.code === "target_changed", notice:job.error || "Operation rejected"};
}
/** Whether one maintenance button is off, and why. `tools`: the lab tools are installed. */
function maintenanceState({action, job, confirmed, connected, tools}) {
    const off = hint => ({startDisabled:true, hint});
    // null until the first answer.
    if (!connected) return off(connected === false ? "重新連線中…" : "正在連線…");
    if (job?.state === "running") return off("操作進行中，完成後才能啟動下一個。");
    if (job?.state === "overdue") return off("超過 30 分鐘仍在執行。不會中止它，完成前無法啟動其他操作。");
    if (action === "test" && !tools) {
        return off(tools === false ? "缺少測試工具，請先執行「安裝測試工具」。" : "正在確認測試工具…");
    }
    if (!confirmed) return off("請先勾選確認。");
    return {startDisabled:false, hint:""};
}
/** A refused sign-in; asking again would count against the five tries. "" for anything else. */
function signInRefusal(status) {
    if (status === 401) return "登入已失效，已停止更新。請重新整理頁面並重新登入。";
    if (status === 429) return "登入失敗次數過多，已鎖定 15 分鐘，已停止更新。請稍後重新整理頁面。";
    return "";
}
/** Why a request to start an operation was not accepted. */
function startRefusal(status) {
    if (status === 400) return "伺服器不接受這個要求，請重新整理頁面後再試。";
    if (status === 403) return "伺服器拒絕了這個要求（來源不符）。請用伺服器的網址重新開啟本頁。";
    return "伺服器沒有正常回應（" + status + "），無法確認操作是否已啟動，請看目前狀態。";
}
function serviceClass(state) {
    return state === "active" ? "pass" : state === "unknown" ? "unknown" : "fail";
}
/** A report is listed only when its ID is safe to put in a link. */
function validRun(run) {
    return typeof run.run_id === "string" && /^[a-fA-F0-9]{12}$/.test(run.run_id) && Array.isArray(run.cases);
}

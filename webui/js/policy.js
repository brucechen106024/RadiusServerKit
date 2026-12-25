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
function serviceClass(state) {
    return state === "active" ? "pass" : state === "unknown" ? "unknown" : "fail";
}
/** A report is listed only when its ID is safe to put in a link. */
function validRun(run) {
    return typeof run.run_id === "string" && /^[a-fA-F0-9]{12}$/.test(run.run_id) && Array.isArray(run.cases);
}

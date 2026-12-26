const assert = require("node:assert/strict");
const vm = require("node:vm");
const {scripts} = require("../support/ui_fixtures");

// Pure decisions: no DOM at all.
const context = vm.createContext({});
vm.runInContext(scripts("policy"), context);
const call = (name, ...args) => JSON.parse(JSON.stringify(vm.runInContext(name, context)(...args)));

const op = {action:"deploy", privileged:true, confirmation:true};
const ready = {op, target:{host:"h"}, locked:false, connected:true, profileInvalid:false, confirmed:true};
assert.deepEqual(call("controlState", ready), {actionDisabled:false, sudoDisabled:false, confirmDisabled:false, startDisabled:false});
for (const change of [{confirmed:false}, {connected:false}, {profileInvalid:true}, {target:null}, {locked:true}, {op:undefined}])
    assert.equal(call("controlState", {...ready, ...change}).startDisabled, true, JSON.stringify(change));
const plain = call("controlState", {...ready, op:{action:"status", privileged:false, confirmation:false}, confirmed:false});
assert.deepEqual(plain, {actionDisabled:false, sudoDisabled:true, confirmDisabled:true, startDisabled:false});

assert.deepEqual(call("jobPayload", op, true, {host:"h"}, "pw"),
    {action:"deploy", confirm:true, reviewed_target:{host:"h"}, sudo_password:"pw"});
assert.equal(call("jobPayload", {action:"status", privileged:false}, false, {}, "pw").sudo_password, "");

assert.deepEqual(call("rejection", 409, {code:"target_changed", error:"moved"}), {profileInvalid:true, notice:"moved"});
assert.deepEqual(call("rejection", 409, {error:"busy"}), {profileInvalid:false, notice:"busy"});
assert.deepEqual(call("rejection", 500, {}), {profileInvalid:false, notice:"Operation rejected"});

assert.deepEqual(["active", "unknown", "failed"].map(s => call("serviceClass", s)), ["pass", "unknown", "fail"]);
const run = {run_id:"0123456789ab", cases:[]};
assert.equal(call("validRun", run), true);
for (const bad of [{...run, run_id:"../x"}, {...run, run_id:1}, {...run, cases:"none"}])
    assert.equal(call("validRun", bad), false, JSON.stringify(bad));

const idle = {action:"repair", job:{state:"idle"}, confirmed:true, connected:true, tools:true};
const state = change => call("maintenanceState", {...idle, ...change});
assert.deepEqual(state({}), {startDisabled:false, hint:""});
for (const [change, hint] of [
    [{confirmed:false}, /勾選確認/],
    [{job:{state:"running"}}, /進行中/],
    [{job:{state:"overdue"}}, /超過 30 分鐘/],
    [{connected:false}, /重新連線中/],
    [{connected:null, job:null}, /正在連線/],
    [{action:"test", tools:false}, /先執行「安裝測試工具」/],
    [{action:"test", tools:undefined}, /正在確認/],
]) {
    assert.equal(state(change).startDisabled, true, JSON.stringify(change));
    assert.match(state(change).hint, hint);
}
// Only the test needs the lab tools, and a finished job does not block the next one.
assert.equal(state({tools:false}).startDisabled, false);
for (const done of ["done", "failed"]) assert.equal(state({job:{state:done}}).startDisabled, false);
const form = {host:"h", port:22, username:"u", password:"p", mode:"auto"};
const install = {form, fingerprint:"SHA256:x", matched:true, confirmed:true, connected:true, busy:false};
const installing = change => call("installState", {...install, ...change});
assert.deepEqual(installing({}), {fetchDisabled:false, startDisabled:false, hint:""});
for (const [change, hint] of [
    [{connected:false}, /Connecting/],
    [{busy:true}, /running/],
    [{form:{...form, host:""}}, /address/],
    [{form:{...form, username:""}}, /user name/],
    [{form:{...form, port:0}}, /port/],
    [{form:{...form, port:65536}}, /port/],
    [{form:{...form, port:22.5}}, /port/],
    [{form:{...form, password:""}}, /password/],
    [{fingerprint:""}, /Get the fingerprint/],
    [{matched:false}, /matches/],
    [{confirmed:false}, /authorize/],
]) {
    assert.equal(installing(change).startDisabled, true, JSON.stringify(change));
    assert.match(installing(change).hint, hint, JSON.stringify(change));
}
// Reading a fingerprint needs no password, and the server allows it while a job runs.
assert.equal(installing({busy:true, form:{...form, password:""}}).fetchDisabled, false);
for (const change of [{connected:false}, {form:{...form, host:""}}, {form:{...form, username:""}}, {form:{...form, port:0}}])
    assert.equal(installing(change).fetchDisabled, true, JSON.stringify(change));
console.log("PASS: webui policy");

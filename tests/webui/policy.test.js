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
console.log("PASS: webui policy");

// Shared dev-only fixtures for the WebUI tests.
const fs = require("node:fs");
const path = require("node:path");

const webui = path.resolve(__dirname, "../../webui");
const source = name => fs.readFileSync(path.join(webui, name), "utf8");
const profile = (host, letter) => ({host, username:"lab", port:22, fingerprint:"SHA256:" + letter.repeat(43)});
const build = profile("192.0.2.1", "A");
const deploy = profile("192.0.2.2", "B");
const operation = (action, role, confirmation, privileged) => ({action, role, confirmation, privileged});
const controllerConfig = {
    mode:"controller", version:"fixture", token:"test-token", profiles:{build, deploy},
    operations:[
        operation("check", "deploy", false, false),
        operation("build-linux", "build", true, false),
        operation("deploy", "deploy", true, true),
        operation("status", "deploy", false, false),
    ],
};
// The wording differs from the server's on purpose: the UI must go by the code.
const staleTarget = {code:"target_changed", error:"Profile no longer matches"};

// Same substitution as rsk-core::ui.
const renderPage = config => source("index.html")
    .replace("__RSK_STYLE__", source("styles.css"))
    .replace("__RSK_SCRIPT__", source("app.js"))
    .replace("__RSK_CONFIG__", JSON.stringify(config).replaceAll("<", "\\u003c"));

module.exports = {source, build, deploy, controllerConfig, staleTarget, renderPage};

if (config.mode === "controller") controller();
else if (config.mode === "server") server();
else { $("refresh").disabled = true; showNotice("Unsupported UI mode."); }

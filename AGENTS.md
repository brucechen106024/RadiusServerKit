<!-- Project integration:begin -->
## AiBridge
Bridge hooks inject knowledge and capture turns; search only if relevant context is absent. Reuse task IDs. Full execution needs explicit authorization. Check `bridge capabilities --json` before automation; obey denials and never bypass elevation or auto-authorize deployment.

For CBM, use `trace_path` for callers/call paths, `search_code` to locate symbols/text, and `get_code_snippet` to read a located symbol instead of whole files. `search_code` rows already show file and lines; read only the lines you need. Use local search/read for literals or known files. Confirm source before edits; inspect source if the index is unavailable. Never send secrets or invent arguments.
<!-- Project integration:end -->

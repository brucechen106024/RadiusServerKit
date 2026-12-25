<!-- Project integration:begin -->
## AiBridge
Bridge hooks inject knowledge and capture turns; search only if relevant context is absent. Reuse task IDs. Full execution needs explicit authorization. Check `bridge capabilities --json` before automation; obey denials and never bypass elevation or auto-authorize deployment.

For CBM, use `trace_path` for callers/call paths, `search_code` to locate symbols/text, and `get_code_snippet` to read a located symbol instead of whole files. `search_code` rows already show file and lines; read only the lines you need. Use local search/read for literals or known files. Confirm source before edits; inspect source if the index is unavailable. Never send secrets or invent arguments.
<!-- Project integration:end -->

## 開發原則（owner，2026-12-25）
- 只維護一套 WebUI 前端（`webui/`）。
- 不再導入 Slint、Qt 或另外開發原生 GUI。
- Windows 與 Ubuntu 共用介面元件及樣式。
- Rust 統一管理操作契約、權限及驗證。
- 不引入 Node.js 或 Python 作為產品執行環境（僅限開發測試使用）。
- 程式與測試要模組化：新功能接在既有模組上，新測試用共用的測試支援，不從頭另寫一套。
- 守住當次計畫：與它無關的缺陷記下來回報，經同意才修。
- 以 TDD 驗證：先寫失敗的測試；每個區塊能單獨自動測試。做法見 `docs/EXTENDING.md`。

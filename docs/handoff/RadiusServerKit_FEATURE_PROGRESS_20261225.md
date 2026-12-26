# RadiusServerKit 全功能開發進度與驗收範圍

日期：2026-12-25（Asia/Taipei）
基準：RadiusServerKit-v0.2.0-alpha.1-Rust-source.zip（交接記載 9a65a21），另參考 A6 packages candidate ZIP。
狀態：Alpha.1 開發中；Alpha.2 尚未核准。

## 摘要
目前已建立可部署、可執行基礎 RADIUS/EAP-TLS 與 Wired 802.1X 測試的平台。不能將其當成完整正式環境的 AAA/NAC 管理產品。應以各功能是否實作、實機驗證與未完成條件判斷，不用測試數計算產品完成率。

## 功能矩陣
| 領域 | 有實作／有驗證的能力 | 未完成／待補驗收 |
|---|---|---|
| R1 Windows | Rust workspace、CLI/BAT、共用 Axum WebUI、SSH key enrollment、指紋 pinning | 完整 WebUI 操作實測、互動 sudo timeout |
| R2 Ubuntu build | 24.04 x86_64 遠端建置、locked Cargo、SFTP、manifest SHA-256 | 最新 SHA 完整重跑；22.04 與 ARM64 未支援驗證 |
| R3 部署 | 首次 install、update/redeploy、status、reboot、repair、rollback、uninstall、HTTPS login 已有 VM 紀錄 | HTTPS 信任驗證、舊 Proxy 設定、互動 Provision 真快照流程、A6 candidate VM 驗收 |
| R4 Direct | 正反密碼、正向 EAP-TLS；歷史紀錄 5/5 | 完整負向 EAP-TLS、其他 EAP 方法、未知 NAS 等更多案例 |
| R4 Wired | 單 client 真 EAPOL、隔離 ICMP gate、logoff、untrusted CA、RADIUS down、PCAP；12/12 | 多 client、持續事件控制器、封包時序/歸屬、異常清理 |
| R5 AAA/NAC | MariaDB 已安裝；基礎 RADIUS | NAS / Users / Groups CRUD、SQL AAA、Accounting、CoA/Disconnect、VLAN、ACL、Wireless WPA2/3-Enterprise、實體 NAS/Switch/AP/ARM |
| R6 PKI/報告 | 獨立 CA、CSR、簽發、CRL/revoke/verify、外部 CSR、測試 CA 隔離、報告下載 | 正式服務 CA activation、live CRL policy、證書更新、PKI WebUI、PKIServerKit/PublicCAKit 整合、完整稽核與安全 PCAP 存取 |
| R7 生命週期 | 版本部署/切換、設定保留、服務重開機恢復 | 完整交易式 rollback、差異更新、可恢復 job、異常資源清理、Reset/Purge、全程 audit |
| WebUI | Windows 控制端、Ubuntu 唯讀狀態、Lab capabilities、報告 | NAS/Users/Groups、AAA policies、PKI、Accounting、完整 topology/live test、管理員角色權限 |

## 已有測試證據
- 279ca76：Windows Rust 164 PASS，Ubuntu VM Rust 162 PASS，shell blocks、management dispatch、PKI PASS。
- 9a65a21：Windows Rust 164 PASS，VM shell blocks、management dispatch PASS，Report CLI 修正已測。
- 先前 Direct 5/5、Wired 12/12，首次安裝、重開機、登入、部署/修復/回退/卸載已有紀錄。
- A6 獨立候選只含套件分組修正及離線 shell test 紀錄；現無 Claude 合併和實機證據，不可當作 baseline 已完成。
- 本輪僅閱讀資料來源、候選 ZIP、驗證文件與靜態原始碼，沒有重跑測試。各歷史證據不可跨 commit 當成最新 gate 全 PASS。

## 版本規劃（使用者確認，2026-12-25）
1. Alpha.2 — 穩定部署基礎：修正 C1–C5、補齊實機驗收，確保現有功能可靠運作。
2. Alpha.3 — RADIUS 管理平台：SQL、NAS、Users、Groups、Accounting、PKI 管理及對應 WebUI。
3. Alpha.4 — 完整 802.1X 實驗室：多 Client、Wireless、動態 VLAN、CoA、持續資料平面控制。
4. Beta — 正式產品驗收：實體設備相容性、完整資安驗證、異常復原、Reset/Purge 及其他 PKI 專案整合。

Alpha.2 進度（`c0e693c`）：C1–C5 經一次獨立審查（Codex，`0dc89d1`），指出的缺陷已修正；複查後再修六項（`980a696`）並在 VM 驗證，其餘列為已知限制（`docs/VALIDATION.md`）。`980a696` 已在還原快照上通過完整首次安裝。上方功能矩陣是 9a65a21 的狀態，細節以 `docs/VALIDATION.md` 最後一節為準。Alpha.2 尚未核准。

## 版本建議（原提案）
1. Alpha.2：先完成 C1–C5（互動 timeout、Proxy 升級相容、Provision、Report、A6），再取得同一 commit 的 Windows/Ubuntu 編譯和 VM 驗收，鎖定可靠基礎。
2. Alpha.3：SQL/NAS/User/Group、Accounting，以及 PKI 管理的最小可用閉環；CLI/API/WebUI 同一資料契約。
3. Alpha.4：多 client、持續 fail-closed 控制器、VLAN、CoA/Disconnect、Wireless 能力矩陣。
4. Beta：實體設備相容性、完整安全/稽核/復原/Reset-Purge、外部 PKI 整合、端到端驗收。

仍需保留 BLOCKED：wireless、reset/purge（未完成前不得繞過）。版本編號只是規劃，需要使用者與 Claude 確認。原先 R5/R6/R7 範圍仍保留，不應因前期測試成功而取消。

## 來源
- README.md、docs/VALIDATION.md（含 279ca76 / 9a65a21 章節）
- docs/handoff/CLAUDE_TO_CHATGPT_CURRENT.md
- docs/RadiusServerKit_Architecture_20261224.md（歷史設計需求，現行平台/UI 以後續決策為準）
- docs/RadiusServerKit_8021X_Virtual_Lab_20261224.md
- A6 candidate docs/VALIDATION.md 及 docs/handoff/CHATGPT_TO_CLAUDE_A6_PACKAGES_20261225.md
- CHATGPT_TO_CLAUDE_CURRENT.md（C1–C5 審查與驗收）

# RadiusServerKit Rust 重構評估

> 2026-12-25 註：目前僅支援 Ubuntu 24.04 x86_64 編譯與部署，22.04 暫緩；本文件中的 22.04 內容為歷史紀錄。現況見 VALIDATION.md。

日期：2026-12-24；狀態：架構建議，尚未實作或批准重構。

## 摘要
建議趁 v0.1.0-alpha.1 仍處早期，將自有管理與自動化核心逐步重構為 Rust。保留成熟的 FreeRADIUS、hostapd、wpa_supplicant、OpenSSL、Nginx、MariaDB、TShark 及 Linux 網路工具；不重寫安全協定、不改變原先九項確認需求。現有 Python 版保留為行為基準，15 項本機測試通過，但 Windows SSH/SFTP、Ubuntu 22.04/24.04 服務部署、真實 EAPOL 均尚未驗收。語言轉換不能替代實機驗收。

## 建議架構
- Cargo workspace：rsk-core（設定、資料結構、錯誤、operation plan、report）、rsk-ssh（host key pin、password bootstrap、key authentication、SFTP）、rsk-deploy（版本化部署）、rsk-api（共用 API contracts）、rsk-pki、rsk-lab（Linux-only）、rsk-capture（TShark）、radiusctl（Windows CLI/local WebUI）、rsk-server（Ubuntu API/jobs）、rsk-helper（最小權限特權操作）。
- Windows：radiusctl.exe，CLI 與 Axum 本機 WebUI 共用核心，loopback bind、CSRF/session protection；支援現有 BAT、PowerShell、Git Bash 薄層啟動器。
- Ubuntu：原生 rsk-server 執行檔，systemd 守護；非 root 管理 API，限制權限 helper 管理 network namespace、systemd、部署，Nginx HTTPS。
- Rust 建議套件：Tokio、Axum、Clap、Serde、SQLx（MariaDB 走 MySQL driver 並實測）、tracing、secrecy/zeroize、russh + SFTP library（須驗收 PIN/密碼/bootstrap/SFTP/算法相容性；或保留系統 OpenSSH 作後端）。鎖定版本並作依賴安全審核。
- PKI：OpenSSL 工具仍為底層；Rust 處理生命週期/授權/信任策略/報告；不自行實作加密。
- Lab：調用 Linux ip/nft/hostapd/wpa_supplicant 等，透過 typed states 管理 create/run/retain/cleanup/crash recovery。使用獨立 namespace 及預設拒絕，不能更改物理 NIC 或 SSH。
- Web assets：延續 HTML/JS/CSS，可嵌入執行檔。WebUI 不需 Qt、Node runtime、Python runtime；Linux 原生服務與工具依賴仍然存在。
- 建置：Windows x86_64-pc-windows-msvc，Ubuntu x86_64-unknown-linux-gnu、後續選 aarch64-unknown-linux-gnu；在 Ubuntu 22.04 或相容基準編譯 Linux 產物再雙版本實測。不假定 Windows Cargo 能直接編譯所有 Linux 依賴。
- 安全：SSH pinned fingerprint、憑證及密碼不出現在命令列/日誌、預設拒絕、allowlist 特權 helper、SQLite 部署 job 台帳可與 MariaDB 認證資料區分。不因 Rust 而自動安全。

## 遷移策略
1. 凍結 alpha.1 的 JSON 設定、CLI 介面、報告格式與 PKI 流程，新增 Rust Workspace，保留行為測試。
2. 先驗證 Windows SSH pin/password/keys/SFTP/取消及遠端執行。完成 Ubuntu 22.04、24.04 native deployment，避免在未驗證的 Python 版本上盲目等價重寫。
3. 以 Axum local/remote API 和 Tokio jobs 取代自有 Python WebUI 後端。
4. Rust 管理 lab/test states，優先證明 direct/wired EAPOL 與實際流量控制，新增 virtual wireless、多 client、VLAN、CoA、Accounting。工具不能用虛擬 PASS 取代真實設備驗證。
5. 完成 MariaDB、PKI、PCAP/解析、update/rollback/reset/uninstall、真實 ARM/Switch 測試。全部功能驗收前不得聲稱完整重構。
6. 比較實測 CPU/RAM、啟動時間、並行測試、部署包大小及錯誤恢復。不得先聲稱固定加速倍數。

## 版本建議
v0.2.0-alpha.1：Rust 控制核心與真實兩版本部署，先通過 SSH/部署/服務閘門。后續 alpha 加入虛擬 lab 與完整管理功能。凍結 Python v0.1.0-alpha.1 作參考，不作正式可用基準。

## 參考
- https://docs.rs/russh/latest/russh/client/trait.Handler.html
- https://docs.rs/tokio/latest/tokio/process/
- https://doc.rust-lang.org/rustc/platform-support.html

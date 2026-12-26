# Rust Edition v0.2.0-alpha.1 validation

> **Historical evidence:** The results below predate the decision B unified WebUI candidate. Slint results apply only to the old code, not the new candidate. See [UI_UNIFICATION.md](UI_UNIFICATION.md) for current verification and blocked gates.

Updated 2026-12-25. Final candidate: `bdecee9` (branch `rust-migration`): the alpha.2 review fixes plus `status` reporting an unverified release as unhealthy. Later work is recorded in the dated sections at the end of this file; the lab VM now runs `9a65a21`. alpha.2 is not declared.

## Scope / decisions
All self-owned application code in Rust; mature native tools retained. Windows controls the build; Linux x86_64 is compiled over SSH. Native OpenSSH/SFTP adapter. **Since 2026-12-25 the only supported build and deploy platform is Ubuntu 24.04 x86_64** (owner decision); 22.04 is deferred. Nine original functional requirements remain targets.

## Environment tested
Windows 10.0.26300, Rust/Cargo 1.101.0, Slint 1.19.1, OpenSSH for Windows 9.5p2. One Ubuntu 24.04.5 VM as build and deploy host: kernel 6.8.0-163-generic, glibc 2.39, OpenSSL 3.0.13, Rust/Cargo 1.101.0, FreeRADIUS 3.2.5, nginx 1.24.0, MariaDB 10.11.14, hostapd/wpa_supplicant 2.10, `eapoltest` 2:2.10-21ubuntu0.4 (installed by `lab-setup`).

## Results at the final candidate
| Gate | Result | Evidence |
|---|---|---|
| R1 Windows | PASS, limits below | `cargo fmt --check`, 48 tests, release build. At `bdecee9` the owner ran `lab-preflight` with the password field in Studio and in the local WebUI: the correct password succeeded and a wrong one gave `sudo authentication failed` in both. Copy output buttons added after that; see limits |
| R2 Ubuntu 24.04 build | PASS | `build_release.bat --all` with `--locked` at `bdecee9`; 46 tests on the VM at `15554e0`; mocked status and baseline script at `bdecee9` |
| R3 deploy | PASS, limits below | `radiusctl deploy --confirm --sudo-password-stdin` at `bdecee9`; installed manifest, binaries and scripts match the hashes below; `status` gives `Health: PASS`. Rollback, repair, failed-install recovery and reboot were checked on earlier builds |
| R4 RADIUS / EAPOL / data plane | PASS, limits below | product CLI at `bdecee9`: direct 5 of 5 (run `0cd537daa800`), wired 12 of 12 (run `2e412f337d0c`) |
| R5+ (multi-client, virtual wireless, SQL, Accounting, CoA, VLAN, physical NAS, full PKI, reset/purge) | NOT_IMPLEMENTED / NOT_RUN | |

## Release lifecycle
- `current` is the activated release, `previous` the last release that passed its checks. A release is marked `.unverified` until it passes, so a failed first install or an interrupted one is never offered for rollback. Releases installed before this rule carry no mark and count as good.
- Stubbed tests (install 24 checks, rollback/repair 27): every install failure exit, `SIGTERM`, failed first install, interrupted install, rollback to and from an unverified release.
- Live on the VM: deploy and redeploy; injected non-loopback listener (install, `rollback` and `repair` fail and disable `rsk-radius`, `repair` recovers after the config is restored); normal `rollback`. These fault injections ran at `d5dd9a2` / `d02dede`; at `9b4972f` only deploy, `repair` (at `a5cb0de`) and the labs ran.
- Not run live: startup-failure and not-listening exits, clean install, interrupted install, power loss, `uninstall`.

## Review fixes (`15554e0`)
- Studio and the local WebUI show the build or deploy profile for the selected action; the request is bound to it and a changed profile is refused. Studio needs "Review target" before Run.
- Linux builds use a snapshot of the source; `manifest.json` (schema 2) records source, script, lockfile and binary hashes. Deploy and `radius.bat verify-release` check them. Schema 1 artifacts must be rebuilt. This is consistency checking, not signing, and says nothing about the Windows executables.
- Checked offline: an extracted product archive verifies; a changed `install.sh`, lockfile or helper, or a schema 1 manifest, is rejected; the source archive can be extracted and packaged again.
- `status` exits nonzero when a service is inactive or VERSION is missing (not a protocol health check). `test` runs direct and wired; wireless stays BLOCKED.
- Script stubs: install 6, release links 24, rollback/repair 27 checks passed.
- Codex reviewed `689f3a4..15554e0` with the requesting-code-review skill: 1 Important (`status` ignored `.unverified`), fixed test-first in `bdecee9`; 1 Minor withdrawn after discussion. It read code only and then agreed to deploy. `bridge review --agent codex` was also tried and returned no review: the diff exceeded its context limit, then it blocked the smaller diff as potentially sensitive.

## Copy output buttons
Added to Studio and the local WebUI after the owner's check. The WebUI button has an offline test; Studio only compiles. Neither has been clicked by hand. No lifecycle script or Linux source changed; Linux artifacts were rebuilt because `webui` and `apps` are part of the source manifest, and were not redeployed.

## sudo password input
- Interfaces: CLI interactive (default when stdin and stdout are terminals), CLI `--sudo-password-stdin`, masked fields in the local WebUI and Studio. Nothing is stored.
- Remote form: `sudo -S -k` with the script's stdin redirected to `/dev/null`. Privileged remote commands are abandoned locally after 1900 s; only the install step also has a remote `timeout` (1800 s).
- Live at `57d4f68` through `radiusctl`: correct password with CRLF succeeded (with BOM at `952e6be`); wrong password, empty input, no flag on piped input, the flag on `status`, deploy without `--confirm` and the flag with `--interactive` were refused.
- Not run: the WebUI and Studio password fields against the VM, the interactive prompt at this candidate, a real remote or local timeout, a passwordless-sudo host.
- Scanning live output for the password is not used as evidence of non-disclosure; that rests on the unit tests and the independent review.
- Independent review of `9c37c21..952e6be`: no Critical, 1 Important (prompt hidden when output is redirected), fixed with a failing test first. Also fixed: masking short passwords revealed them.
- Deferred minors: a stdin caller must close the pipe; a remote install timeout surfaces as exit 124 without a timeout message; the staging cleanup after a timeout has no deadline; closing Studio mid-operation leaves `ssh` running; the process stdin buffer may keep a copy until exit; no test drives `exec_sudo` itself, and the kill test does not prove the child died.

## Lab tools
`lab-setup` (needs confirmation and sudo) installs missing lab tools with `apt-get --no-upgrade`. On the VM, with `eapoltest` removed, direct EAP-TLS was BLOCKED; after `lab-setup` it was 5 of 5, and the FreeRADIUS and nginx package versions were unchanged. It was invoked through `manage.sh`; through `radiusctl` only the confirmation refusal was checked. `scripts/install.sh` still installs hostapd, wpasupplicant, nftables, tcpdump and tshark on production hosts.

## Limits
- No VM snapshot or clone has been confirmed. Fault injection ran on the lab VM with the config restored afterwards.
- Product path: on 2026-12-25 the owner ran `deploy.bat --confirm --interactive` over the existing install and typed the sudo password; it completed. Checked afterwards: four units active, listeners loopback only, installed binaries and scripts match the hashes below, `previous` is the release before, no `.unverified` mark.
- Reboot: the VM booted at 04:20 on 2026-12-25, after that deploy. All four units were active and enabled, listeners loopback only, and HTTPS answered 401 without a login. Labs were not rerun after the reboot.
- Tunnel login: after the reboot the owner opened the remote WebUI through the SSH tunnel and logged in. It showed version 0.2.0-alpha.1, four services active, the lab tools available and the run history. Whether the certificate fingerprint was compared was not reported; the certificate is not installed as trusted.
- The run history has no time column and is not in time order.
- Local WebUI and Studio: only `status` was run. Product-path labs: on 2026-12-25 the owner ran `radius.bat lab-direct` and `lab-wired` with `--confirm --interactive`, after the reboot: direct 5 of 5 (run `63301437c9bc`), wired 12 of 12 (run `21da2773c457`).
- Initial admin password: not reset; the initial password file is still present.
- Stored lab sudo password used by the local test helper: not removed (owner instruction).
- Lab: one client, a namespace ICMP gate, not a switch port, bridge or VLAN. Direct EAP-TLS is positive only. `packet_evidence` checks that EAPOL, Access-Accept, Access-Reject and ICMP request and reply are present, not their order or attribution.
- `eapol_test` receives the random per-run lab secret in argv; it is visible to local users while it runs.
- `lab-wired-keep`: keys and secret are root-only; `wired.pcap` is mode 0644 inside a 0750 `root:freerad` directory.
- FreeRADIUS opens one ephemeral UDP port on `0.0.0.0` and one on `::`. They are proxy sockets: with `proxy_requests = no` in an isolated namespace they disappear. The unit has `IPAddressDeny=any` with `IPAddressAllow=localhost`.

## SHA-256 (built from `bdecee9`)
    d597e9a806c1c4dc93c2a659b5188229e8b6ecf3b856f024ece7fc7287c86934  Cargo.lock
    c8742bceedf1857b04e880e1e99537d3a0c12819eafa0484b5348173cfba8aa2  radiusctl.exe
    cf412c8420780e640b655afd7a6c02d013dbb2efffa8b31d0e25c2a8eedde6f7  radiusstudio.exe
    148085f88c3be0077bdbbfa530777a80f3f1971d43ee9a86dcb435c729f24d1f  rsk-server
    a3bade43697a5b449fb9b36b49c92b8b5bdedf54c8dda88ae4751dd736088b5f  rsk-helper
    d15bc57b59811cb73450b9b90d3fe003a139b1a86337ac24f6f49629926c9cd7  manifest.json
    f4558657bad6e6a82874d6df92bc09f368a3a72c9116a82c0711accbc0a2a87c  scripts/install.sh
    bd618349b2940eda5673ce542db4cc182a5a9a9f368708706c78fe44dad34e33  scripts/manage.sh

## Required gates
R1: cargo fmt/check/test/build on Windows, Slint launch, both local interfaces, key protection.
R2: Ubuntu 24.04 remote build, locked dependencies, artifact verification.
R3: SSH/SFTP enrollment, idempotent native deployment, service/reboot recovery, HTTPS trust.
R4: real direct RADIUS and wired EAPOL, actual controlled data plane; positive and negative EAP-TLS.
R5: multi-client, virtual wireless, VLAN, CoA, Accounting, actual NAS and ARM interoperability.
R6: secure SQL/PKI admin, external CA/CRL and test trust isolation, capture decoding/PCAP access.
R7: robust cancel/retain/recovery, delta update and full reset/purge, authorization and audit.
Do not represent project as fully complete until all claimed capabilities pass real tests.

## Deployment of the module split (2026-12-25, `07c44b8`)
- Built with `build_release.bat --all`; on the Ubuntu 24.04 VM: `cargo test --locked --workspace` 51 passed, `tests/test_manage_baseline.sh` PASS, `tests/test_pki.sh` PASS with the real `rsk-helper`.
- `deploy --confirm --sudo-password-stdin` completed; `status` gives `Health: PASS`; direct 5 of 5 (run `e92c85c342ff`), wired 12 of 12 (run `02bce952f43a`); no namespace left.
- Installed `rsk-helper` `1fef05b5…caee1` and `rsk-server` `78ef7df2…691c` match the built artifacts; `current` `…20261225074639-26558`, `previous` `…20261225055803-17235`; no `.unverified` mark.
- Not run: the failed-cleanup path of a lab on real namespaces, the WebUIs against this build.

## Every module tested (2026-12-25, `cb112e9`)
- All 15 modules or entry points that had no unit test now have one; each runs alone with `node tests/run.js <block>`, and `tests/test_run_blocks.js` fails when a module with code has none. Breaking the code of each block on purpose made its test fail.
- Behaviour change: an incomplete PKI (certificates without `ca.key`) is now refused instead of regenerated.
- On Windows 90 Rust tests passed; on the Ubuntu 24.04 VM `cargo test --locked --workspace` 90 passed, `tests/test_manage_baseline.sh` PASS, `tests/test_pki.sh` PASS with the real `rsk-helper`.
- `deploy` completed; `status` gives `Health: PASS`; direct 5 of 5, wired 12 of 12; no namespace left.
- Installed `rsk-helper` `fbed4d4a…e225` and `rsk-server` `ac603b47…be35` match the built artifacts; `current` `0.2.0-alpha.1-20261225080701-33935`, `previous` `0.2.0-alpha.1-20261225074639-26558`; no `.unverified` mark.
- Not run: the failed-cleanup path of a lab on real namespaces, the refusal of an incomplete PKI on the VM, the WebUIs against this build.

## WebUI and deployment scripts split into blocks (2026-12-25, `147c1d2`)
- Tests written first and seen to fail; then `webui/app.js` became `webui/js/`, and `install.sh`, `manage.sh` moved their work into `scripts/lib/`. A deliberate break in each new file made its test fail.
- Ubuntu 24.04 VM: 91 Rust tests, 10 shell block tests, `test_manage_baseline.sh` and `test_pki.sh` PASS. On Windows `node tests/run.js --browser` PASS.
- On the VM: deployed twice, `repair`, `rollback` twice (there and back), each `status` `Health: PASS`; direct 5 of 5, wired 12 of 12; no namespace left; installed binaries match the build; no `.unverified` mark.
- WebUIs on this build: local `status` action done with `Health: PASS`; server page shows four active services and downloads a report; HTTPS ingress answers 401 without a login.
- Not run: `uninstall`, a first install on a fresh machine, the web login with the admin password, deployment actions from the local WebUI.

## Fixes from the dispatched review (2026-12-25, `3153e34`)
- The 17 breaks Codex listed now fail a Rust test; so do the later ones about handler profile roles, SSH modes, report order and extra scripts.
- Ubuntu 24.04 VM: 108 Rust tests, 11 shell block tests, `test_manage_baseline.sh`, `test_pki.sh` PASS. `node tests/run.js --browser webui` PASS on Windows.
- Deployed twice, `repair`, `rollback` twice, each `status` `Health: PASS`; `test` (direct and wired labs) exit 0; no namespace left; installed binaries and `scripts/lib` match the build; no `.unverified` mark.
- Local WebUI `status` done; server page shows four active services; HTTPS ingress answers 401 without a login.
- Not run: the exposed-listener refusal on the real VM (mocked tests only), `uninstall`, a first install on a fresh machine, web login with the admin password.

## 2026-12-25 流程測試改造後的部署（`cb647f2`，測試 VM）
- Windows：`node tests/run.js --browser` 的 Windows 項目通過（瀏覽器檢查需指定 Playwright 與瀏覽器路徑）。
- VM：Rust 145 項、shell 區塊、管理腳本分派、PKI 撤銷通過。
- 部署、`status`（`Health: PASS`）、直接認證 5 案例、有線認證 12 案例通過。
- `uninstall` 後重新部署、RADIUS 暴露時停用、管理密碼登入網頁通過（見流程測試計畫）。
- 本地與 VM 網頁可用。全新機器首次安裝未驗證。

## 2026-12-25 遠端指令逾時與監聽提示（`534a7da`，測試 VM）
- Rust 149 項、shell 區塊、管理腳本分派、PKI 通過；建置、部署、`status`、直接與有線認證通過。

## 2026-12-25 逾時複查後的修正（`066c069`，測試 VM）
- 主機指紋檢查加上逾時；私鑰權限保護逾時會移除私鑰；遠端建置由建置機端限時。
- Windows 154 項、VM 152 項 Rust 測試、shell 區塊、管理腳本分派、PKI 通過；建置、部署、`status`、直接與有線認證通過。

## 2026-12-25 全新機器首次安裝（`066c069`，測試 VM 還原到初始快照）
- 安裝前：沒有本產品的目錄、單元和相關套件，只有 SSH 與系統 DNS／DHCP 在監聽。
- 註冊、`check`、`deploy`、`status`（`Health: PASS`）、`lab-setup`、`lab-preflight`、`test`（19 項 PASS）通過。
- 網頁：未登入與錯誤密碼 401，初始密碼 200；三個服務與 MariaDB 已啟用，沒有暫存目錄或 namespace 殘留。
- 使用既有的 Linux 產物，沒有在全新主機上建置。重開機後的狀態未驗證。
- 觀察：FreeRADIUS 另有兩個隨機 UDP 埠聽在 `0.0.0.0` 與 `[::]`（代理用 socket，未修改）。

## 2026-12-25 一鍵部署與代理埠（`279ca76`，測試 VM）
- FreeRADIUS 代理已停用（`09d8ded`）：UDP 只剩 loopback 的 1812、1813、18120。
- 在全新安裝的系統上裝工具鏈並建置成功；清除產品、套件與資料後重新部署通過。
- 重開機後 `status` `Health: PASS`，認證 19 項 PASS，網頁登入正常。
- 移除產品、套件和控制端公鑰後，`provision.bat --confirm --sudo-password-stdin` 一個指令完成（約 2.5 分鐘）：重新註冊、部署、認證測試。
- Windows 164 項、VM 162 項 Rust 測試、shell 區塊、管理腳本分派、PKI 通過。
- 未涵蓋：終端機的密碼提示（需要人操作）、在還原的快照上跑一鍵部署。
- 既有缺陷，未修：`report` 指令不使用 sudo，但 `/var/lib/radiusserverkit/reports` 只有 root 與 `rskweb` 能讀；一般 SSH 帳號得到空白結果且結束碼 0。網頁的報告清單正常。

## 2026-12-25 `report` 改用 sudo（`9a65a21`，測試 VM）
- 上述 `report` 缺陷已修：需要 sudo；目錄讀不到時報錯；不佔部署鎖。
- Windows 164 項 Rust 測試、VM shell 區塊與管理腳本分派通過。部署後 `report` 列出報告，沒給密碼時回報需要 sudo。

## 2026-12-25 ChatGPT 審查的 C1–C5（`2d37904`，測試 VM）
- C1：終端機模式的 sudo 有本機時限（1900 秒），安裝保留遠端 `timeout`。VM 上以 `ssh -tt` 送出相同的遠端指令完成安裝（26 秒，exit 0）；沒有在 Windows 主控台實際打字操作 `--interactive`。
- C2：部署、`repair`、`rollback` 檢查 proxy 設定與 RADIUS 主程序的 UDP socket，只警告不改寫。VM 上暫時改回 `proxy_requests = yes`：警告列出兩個對外埠，`repair` exit 0 且設定未被改寫；還原後警告消失。
- C3：`provision` 不接受 `--interactive`；失敗時列出完成與未執行的步驟。VM 上給錯 sudo 密碼停在 `deploy`。未在還原的快照上執行。
- C4：報告目錄缺失或是符號連結時回報 BLOCKED；存在且沒有報告才是空清單。
- C5：正式安裝只裝 RADIUS、MariaDB、nginx、apache2-utils、openssl、iproute2；`lab-setup` 不停用原本就裝好的 hostapd。只用 stub 測過，未在乾淨主機上驗收。
- 測試：Windows `node tests/run.js` 通過；VM `cargo test --locked --workspace` 169 passed，shell 區塊 11 個、管理腳本分派、PKI 通過。
- 部署後 `status` `Health: PASS`、`test` 19 項 PASS、`report` 6 份，沒有暫存目錄或 namespace 殘留。

## 2026-12-25 C3、C5 乾淨環境驗收（`0dc89d1`，測試 VM）
- C3：VM 還原到只有 SSH 的初始快照。第一次 `provision`（`2d37904`）在 `lab-setup` 失敗：剛開機的 Ubuntu 由 `unattended-upgrades` 佔住套件鎖，apt 結束碼 100。`0dc89d1` 讓安裝等鎖最多 600 秒。之後刻意佔住鎖 90 秒，`provision` 193 秒完成，`lab-setup` 單獨執行 92 秒完成。重跑沒有重產控制端金鑰、憑證、網頁密碼或重複加入公鑰。修正後沒有再從快照重跑一次。
- C5：以安裝前的套件清單移除所有新增套件（不是快照還原），套件集合與初始相同。只跑 `deploy`：裝了 freeradius、nginx、MariaDB、apache2-utils；沒有 hostapd、wpasupplicant、tshark、eapoltest（nftables、tcpdump、iputils-ping 是映像原有的）。四個服務 active/enabled，RADIUS 與 HTTPS 只聽 loopback，`test` 為 BLOCKED（exit 1）。
- 之後 `lab-setup`、`test` 19 項 PASS，沒有升級既有套件；再部署沒有移除任何套件，`Health: PASS`。
- 網頁：未登入與錯誤密碼 401，初始密碼 200，列出 4 份報告。

## 2026-12-26 獨立審查後的修正（`c0e693c`，測試 VM）

Codex 審查 `0dc89d1`，C1–C5 均判為部分達成。指出的缺陷中，下列已修正：保留版本（hold）的套件被當成未安裝；等套件鎖期間禁止啟動服務；`apt-get update` 不等清單鎖；重新部署停用非本次安裝的 `nginx`／`freeradius`；SSH 斷線時刪掉遠端暫存目錄；`provision` 丟掉警告、早期失敗沒有摘要；`check`、`lab-preflight` 缺少需要的工具仍成功；遠端網頁把讀不到的報告顯示為沒有報告。

- 自動測試：Windows 與 VM 的 Rust 測試各 182 項、shell 區塊 12 個、管理指令分派通過。22 個刻意拿掉的修改都讓測試失敗。
- 部署後 `Health: PASS`，認證測試 19 項 PASS，`lab-preflight` exit 0。
- 實機重現：使用者啟用且 hold 的 `hostapd` 在 `lab-setup` 後仍啟用；套件清單鎖住 40 秒仍完成；移走 `nft` 時 `lab-preflight` exit 2；移走報告目錄時 `/api/reports` 回 500、`report` exit 2；使用者啟用的 `nginx` 在 `provision` 後仍啟用；`provision` 顯示 proxy 警告。
- 行為改變：只做 `deploy`、沒跑 `lab-setup` 的主機，`lab-preflight` 現在回傳非零。
- 未驗證：首次安裝路徑沒有從快照重跑；安裝中途真的斷線；`--browser`（本機沒有 Playwright）；主控台手動輸入密碼；這次修正尚未再次獨立審查。
- 未處理：`nginx.conf` 每次部署覆寫（產品自己的設定）；註冊登入沒有時限（等人輸入密碼）；proxy 檢查查詢失敗時不出聲；單一損壞的報告檔會略過。

## 2026-12-26 複查後的修正與已知限制（`980a696`，測試 VM）

Codex 複查 `c0e693c`，C1–C5 仍判部分達成。修正六項：`policy-rc.d` 建立前重新確認、不覆蓋他人的檔案或連結；安裝不再於禁止服務啟動時排隊等鎖，改為重試；`lab-preflight` 加查 `eapol_test`；沒有 `ss` 的主機 `check` 不再失敗；部署逾時或斷線的訊息同時包含原因與保留位置；等鎖重試有對應的測試。

- 自動測試：Windows 與 VM 的 Rust 測試各 182 項、shell 區塊 12 個、管理指令分派通過；拿掉六項修正各有測試失敗。
- 部署後 `Health: PASS`，認證測試 19 項 PASS，`check`、`lab-preflight` exit 0。
- 實機：套件鎖被佔住時執行首次安裝的套件步驟，完成且 68 次取樣中沒有看到 `policy-rc.d`，結束後無殘留。這不是在還原快照上的完整首次安裝。
- 這次修正沒有再送獨立審查（使用者決定）。

### 已知限制（不在本階段修正）

- 首次安裝中途失敗後，若使用者另外安裝並啟用 `nginx`／`freeradius`，重跑會停用它。
- 多次斷線會在伺服器 `/tmp` 累積保留的暫存目錄，重開機後清除；本機的 `ssh` 被訊號終止時仍會刪除目錄。
- 安裝期間（含下載）服務仍被禁止啟動；安裝程式被 `SIGKILL` 時 `policy-rc.d` 會留下。
- 每次部署覆寫產品自己的 `nginx.conf`。
- 遠端網頁：狀態查詢卡住時畫面停在舊資料；單一損壞或讀不到的報告檔會略過。
- proxy 檢查在查詢失敗時不出聲；`lab-preflight` 不檢查 `ss`。
- 註冊登入沒有時限（等人輸入密碼）；逾時後子程序可能仍持有管線；很短或非 UTF-8 的密碼若被遠端回顯不會遮蔽。
- 第二次審查另列出一些「拿掉功能仍通過」的測試，除等鎖設定外未逐一實測。
- 尚未驗收：還原快照上的完整首次安裝（C3）、主控台手動輸入密碼、`--browser` 測試。

## 2026-12-26 還原快照上的完整首次安裝（C3，`980a696`，測試 VM）

VM 還原到初始快照（沒有產品目錄與套件，只開 SSH，剛開機）後執行一次 `provision.bat --confirm`：八個步驟完成，exit 0，`Installed and tested.`，共 726 秒（多數時間在下載測試工具，鏡像站約 0.6 MB/s）。

- `status` 為 `Health: PASS`；報告為 direct、wired 共 19 項 PASS。
- 四個服務 active 且 enabled；發行版的 `freeradius`、`nginx` 停用；對外只有 SSH。
- 網頁 HTTPS：未登入 401、錯誤密碼 401、初始密碼 200。
- 沒有 `policy-rc.d`、暫存目錄或 network namespace 殘留。
- 成功步驟的輸出不保留，無法確認這次是否遇到套件鎖。密碼由管線提供，不是在主控台輸入。

這次取代上一節「尚未驗收」中的 C3 首次安裝。仍未驗收：主控台手動輸入密碼、`--browser` 測試、只跑 `deploy` 的 C5 情境在快照上（先前以移除套件方式驗收）。

## 2026-12-26 主控台輸入密碼與瀏覽器測試（`980a696` 之後的文件版本）

- 使用者在 Windows 主控台執行 `provision.bat --confirm`，輸入一次 sudo 密碼，八個步驟完成，`Installed and tested.`。
- `node tests/run.js --browser` 在 Windows 通過（Playwright 裝在版本庫外，使用系統的 Google Chrome）。

## 2026-12-26 一般模式（功能 commit `36e4b60`..`235432b`，Ubuntu 24.04 測試 VM）

實機結果：

- 既有的開發者模式安裝，不加參數重新部署後維持開發者模式，只聽本機。
- `deploy --general`：對外只多開 443，RADIUS 仍只聽本機；網頁的四個按鈕在真正的 Chrome 都成功。
- 安全檢查：未登入 401；密碼錯 5 次後 429，偽造 `X-Real-IP` 也一樣；跨來源 `POST` 403；要求 `uninstall` 回 400；非 `rskweb` 帳號連不上管理 socket。
- 重開機後服務恢復。
- 回到沒有網頁登入功能的舊版：網頁上拒絕；命令列回版後只聽本機、仍需密碼、沒有 `rsk-admin`。
- 從該舊版重新部署一般模式成功。
- 刻意讓部署在 RADIUS 設定檢查失敗：一般模式完整保留，沒有殘留。

還原到初始快照後的全新安裝：使用者執行 `provision`，VM 上只有一個版本、沒有上一版、沒有編譯工具，模式為一般模式，只對外多開 443，四個服務正常。使用者從網頁登入並執行認證測試兩次、安裝測試工具一次，管理紀錄三項皆 exit 0；direct 5 個與 wired 12 個案例全部 PASS，不含 wireless。使用者確認安裝視窗顯示了網址與初始密碼。

案例數更正：本文件前面各節的「19 項 PASS」包含兩次執行本身的 PASS，實際案例為 17 個。

整體功能審查另發現兩項缺陷並已修正：首次一般模式部署失敗後 `repair` 不會啟動 `rsk-admin`；首次安裝後段失敗再重跑時不顯示初始密碼。兩項修正都有自動測試（`shell::release`、`rsk-deploy`）。`repair` 那項已在實機驗證：停用 `rsk-admin` 後執行 `repair`，服務啟用並啟動、四個服務正常、仍需密碼。初始密碼那項尚未實機驗證。

後續修正（`21a2b10`，實機驗證）：RADIUS 設定檔故意寫壞時，安裝以 exit 1 結束並印出出錯的檔案與行號，服務維持運作；一般模式的狀態頁列出 `rsk-admin`。

### 已知限制

- 一般模式只支援 IPv4。
- 私有網段允許清單不含 VPN／CGNAT 使用的範圍。
- 不能從網頁改密碼。
- 命令列回版會印出整份 `freeradius -XC` 輸出。
- 切換到一般模式途中被 `SIGKILL` 或斷電，不會自動還原；需指定要的模式重新部署。（未實機驗收）
- 在一般模式的伺服器上安裝比模式功能更舊的版本後，需執行 `sudo chown root:www-data /etc/radiusserverkit/web.htpasswd`，而且 `rsk-admin` 仍保持啟用。（未實機驗收）

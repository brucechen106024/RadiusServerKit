# 踩過的坑

## 部署與腳本

| 症狀 | 原因 | 處理 |
|---|---|---|
| 健康檢查通過，但服務其實沒起來 | 檢查得太早，沒有任何埠可比對 | 先等埠出現，再檢查綁定位址 |
| 回滾回報成功，服務卻對外監聽 | 只做 `systemctl restart` | 安裝、回滾、修復共用同一套健康檢查 |
| `previous` 指到壞版本或遺失 | 太早更新 symlink | 通過全部檢查才更新 |
| 失敗的首次安裝變成回滾目標 | 沒有區分版本是否驗過 | `.unverified` 標記 |
| 被 signal 中斷時沒有還原 | `EXIT` trap 裡的 `$?` 不可靠 | 用成功旗標 |
| 裝套件時服務用預設設定啟動 | 套件安裝後自動啟動 | `policy-rc.d` 回傳 101，裝完移除 |
| 查到服務 `inactive`，其實正常 | 查錯 unit 名稱 | `systemctl list-units 'myapp*'` 先確認名稱 |
| 腳本在 Linux 出現 `$'\r': command not found` | CRLF | `.gitattributes` 設 `*.sh text eol=lf` |
| 畫面顯示 A 主機，實際操作到 B 主機 | UI 顯示啟動時讀的設定，執行時重新讀檔 | 把使用者看過的目標連同請求送出，執行前比對，不同就拒絕；切換動作時清掉授權勾選 |
| 同版本號混到不同批次的執行檔與腳本 | 清單只記版本與執行檔雜湊 | 建置時對原始碼做快照，清單記下來源、腳本、lockfile、執行檔的雜湊，部署與打包前核對 |
| 服務掛了但 `status` 回傳 0 | `systemctl is-active ... \|\| true` 吃掉結果 | 累積失敗旗標，最後以它結束 |
| 使用者執行指令只得到「需要確認」 | 給的步驟漏了必要參數 | 步驟寫完整指令 |

## 密碼與遠端 sudo

用 stdin 給遠端 sudo 密碼時，讓腳本讀不到它（主機免密碼時 sudo 不會讀走），並忽略快取授權：

```bash
ssh -T user@host "sudo -S -k -p '' -- sh -c 'exec </dev/null; exec \"\$@\"' sh bash /path/script.sh"
```

| 症狀 | 原因 | 處理 |
|---|---|---|
| 遮蔽後的輸出反而看得出密碼 | 短密碼出現在一般單字裡，被整批換掉 | 不要靠字串取代；若要做，只處理夠長的密碼 |
| 錯的密碼看似成功 | sudo 快取授權 | 加 `-k` |
| WebUI 錯誤訊息帶出密碼 | JSON 解析錯誤會引用原始內容 | 回固定訊息 |

## Windows

| 症狀 | 原因 | 處理 |
|---|---|---|
| SSH 參數解析異常 | `PATH` 先找到 Git 附的 `ssh.exe` | 固定用 `%SystemRoot%\System32\OpenSSH\ssh.exe`，用 `where ssh` 檢查 |
| `ssh-keyscan` 回 `unsupported KEX method sntrup761x25519` | Windows 內建 OpenSSH 9.5 的 `ssh-keyscan` 與 Ubuntu 24.04 協商失敗 | 用 `ssh -o StrictHostKeyChecking=accept-new -o PreferredAuthentications=none` 取金鑰到暫存檔，再比對帶外指紋 |
| `.bat` 出現「不是內部或外部命令」的亂碼 | UTF-8 中文註解被 codepage 950 解析 | `.bat` 只用 ASCII |
| 打包出的 `.zip` 打不開 | `PATH` 先找到 Git 的 GNU `tar`，產出的其實是 tar 檔 | 固定用 `%SystemRoot%\System32\tar.exe`，打包後用解壓工具驗一次 |
| 重導向輸出時指令像當掉 | 只看 stdin 是終端機就進互動模式，`ssh -t` 的密碼提示跑進檔案 | stdin 與 stdout 都是終端機才互動 |
| 代理的 shell 找不到 `cargo` | 子行程的 `PATH` 沒有工具鏈目錄 | 見下方 |
| 從 Git Bash 呼叫 `.bat` 失敗或卡住 | 環境設了 `NoDefaultCurrentDirectoryInExePath`，且 stdin 開著 | 見下方 |
| 測 askpass 是否被啟動，複製的系統程式沒有任何輸出 | OpenSSH 啟動的 askpass 讀不到 `ssh` 的 stdin；複製出去的 `whoami.exe` 沒有訊息資源，什麼都不印 | 測試時編一支只印出 passphrase 的小程式當 askpass，金鑰解得開才算啟動過（`crates/rsk-ssh/src/enroll.rs`） |

```bash
export PATH="$HOME/.cargo/bin:$PATH"
env -u NoDefaultCurrentDirectoryInExePath cmd //c '.\build.bat' </dev/null
```

## FreeRADIUS / 802.1X

以下路徑為 Ubuntu 預設的 `/etc/freeradius/3.0/`。

| 症狀 | 原因 |
|---|---|
| 設了 loopback 仍對外監聽 1812/1813 | `sites-enabled/` 裡還有 `ipv6addr = ::` 的 listener |
| 多出隨機 UDP 埠 | 代理（proxy）用的 socket |
| EAP-TLS 測不了 | 沒有 `eapol_test`，它是獨立套件 `eapoltest` |

只聽 loopback 時，每個 `listen` 區塊都要改，IPv4 與 IPv6 各一：

```text
listen {
    type = auth
    ipaddr = 127.0.0.1
    port = 1812
}
listen {
    type = auth
    ipv6addr = ::1
    port = 1812
}
```

不做代理時，在 `radiusd.conf` 設定（新安裝由產品寫入；舊安裝保留原設定，部署與 `repair` 只印出警告）：

```text
proxy_requests = no
```

檢查與除錯：

```bash
sudo freeradius -XC                                   # 只驗設定
ss -H -lun | awk '{print $4}'
sudo apt-get install -y --no-upgrade eapoltest
```

直接 EAP-TLS 測試，`eap-tls.conf`：

```text
network={
    key_mgmt=IEEE8021X
    eap=TLS
    identity="testclient"
    ca_cert="/path/ca.pem"
    client_cert="/path/client.pem"
    private_key="/path/client.key"
}
```

```bash
eapol_test -c eap-tls.conf -a 127.0.0.1 -p 1812 -s "$LAB_SECRET"   # 成功時最後一行 SUCCESS
```

`eapol_test` 的 secret 只能從 argv 傳入，同機使用者看得到，所以只用隨機產生的實驗用 secret。

## 測試

| 症狀 | 原因 | 處理 |
|---|---|---|
| 負向案例永遠通過 | 斷言不可能失敗 | 改壞被測行為驗一次 |
| 抓包是空的也通過 | 沒有對內容斷言 | 用 `tshark -Y` 檢查必要封包 |
| 文件寫 PASS，但其實是舊版本測的 | 改了程式沒重跑 | 每項證據標 commit |
| repo 多出不明檔案 | stub 測試寫錯 | 跑完檢查 `git status` |

## 套用外部 candidate 壓縮檔

| 症狀 | 原因 | 處理 |
|---|---|---|
| 覆蓋後近期功能消失 | 壓縮檔以舊版為基準 | 找出它的基準版本，做三方合併；不要直接覆蓋 |
| 改寫介面後按鈕不見 | 新介面沒有移植基準之後加的功能 | 逐項對照舊頁面，並移植舊測試的斷言 |
| `cargo --locked` 拒絕附帶的 `Cargo.lock` | lock 是手工修剪的 | 還原自己的 lock，執行 `cargo metadata` 讓 Cargo 修剪，確認版本沒變 |

## 剛開機的 Ubuntu 佔住套件鎖

`unattended-upgrades` 開機後會佔用 `/var/lib/dpkg/lock-frontend` 數分鐘，`apt-get` 預設直接失敗（exit 100）。安裝指令要加 `-o DPkg::Lock::Timeout=600`。在清過套件但沒重開機的機器上測不出來，要用剛還原、剛開機的系統，或自己佔住鎖重現：

```bash
sudo python3 -c 'import fcntl,time; f=open("/var/lib/dpkg/lock-frontend","w"); fcntl.lockf(f, fcntl.LOCK_EX); time.sleep(90)'
```

要把測試機退回「安裝前」的套件狀態，先存 `dpkg-query -W -f='${Package}\n' | LC_ALL=C sort`，之後只移除多出來的套件。兩份清單都要用 `LC_ALL=C` 排序再比對，移除前先 `apt-get -s purge` 模擬。

`DPkg::Lock::Timeout` 只管 dpkg 鎖；`apt-get update` 用的 `/var/lib/apt/lists/lock` 不受它控制，遇到佔用會直接失敗，要自己重試（`scripts/lib/apt.sh`）。

## 「已安裝」不只一種狀態

被 `apt-mark hold` 的套件，`dpkg-query` 的 `${Status}` 是 `hold ok installed`。只比對 `install ok installed` 會把它當成沒裝。比對 ` ok installed$`。

## Codex 唯讀審查：指令全部被拒絕

`codex exec --ignore-user-config` 會連 Windows 沙箱設定一起略過，結果每個指令都是 `Rejected`，但程序仍以 0 結束。補上 `-c 'windows.sandbox="elevated"'`（沿用使用者設定的值），並檢查輸出裡實際執行過指令。

## 不要在禁止服務啟動時排隊等鎖

`policy-rc.d` 是全系統的。建立它之後用很長的 `DPkg::Lock::Timeout` 排隊，背景更新的服務這段時間都起不來。改成 `DPkg::Lock::Timeout=0`，鎖被佔用就移除 `policy-rc.d`、稍後重試（`scripts/lib/packages.sh`）。建立時用 `set -C`，避免覆蓋等待期間別人建立的檔案。

## 切換模式時，舊行程還在用舊設定

`systemctl enable --now` 不會重啟已在執行的服務。同時啟動 nginx 和網頁服務，會讓不驗密碼的新 nginx 設定接到仍在開發者模式的 `rsk-server`。先停 nginx、重啟網頁服務、確認未帶密碼得到 401，最後才啟動 nginx（`scripts/lib/health.sh` 的 `restart_units`；`rsk-nginx.service` 的 `ExecStartPre` 在開機時做同樣檢查）。

## 互動部署問了兩次 sudo 密碼

首次安裝一般模式時，`deploy` 在終端機（互動模式）裝完後，會再開一個新的 `ssh -t` 連線讀初始密碼檔（`crates/rsk-deploy/src/welcome.rs`）。這是另一個終端機工作階段，sudo 預設不沿用前一個的授權，所以再問一次，不是密碼打錯。互動模式下控制端沒有密碼可重用。`provision` 開頭收一次密碼、之後都經 stdin 交給 sudo，不會問第二次。

## 只回一次的秘密，被網頁當成過期回應丟掉

伺服器只在一個 `GET /api/job` 回應裡給初始密碼。網頁輪詢時，使用者若在回應到達前送出另一個要求，原本「過期回應一律丟棄」的判斷會連密碼一起丟掉，之後再也拿不到。先取出只給一次的欄位，再判斷回應是否過期（`webui/js/controller.js`）。也只能有一個輪詢者。

## 同源檢查下，網頁自己的 `POST` 也被擋

回應帶 `Referrer-Policy: no-referrer` 時，`fetch` 設 `mode:"same-origin"` 會讓瀏覽器送出 `Origin: null`，伺服器比對 `Origin` 與 `Host` 就拒絕（403）。用 `fetch` 預設的 mode（`webui/js/server.js`）。

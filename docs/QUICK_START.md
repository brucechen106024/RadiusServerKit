# RadiusServerKit 快速上手

適用版本：0.2.0-alpha.1（Alpha，尚未可用於正式環境）。控制端是 Windows，伺服器是 Ubuntu 24.04 x86_64。

## 先知道目前能做什麼

| 可以 | 還不行 |
|---|---|
| 一鍵部署 FreeRADIUS、nginx、MariaDB 與管理網頁 | 讓實體交換器或 AP 連上來認證（RADIUS 只聽本機） |
| 在伺服器內跑直接認證與有線 802.1X 實驗，看報告 | 管理使用者、NAS、群組、計費 |
| 查看服務狀態、修復、回復版本、移除服務 | 無線實驗、VLAN、CoA |

下文的 `伺服器IP`、`帳號`、`指紋` 換成你自己的值。指令在專案根目錄的「命令提示字元」執行；PowerShell 要在前面加 `.\`。

## 1. 準備

**伺服器（Ubuntu 24.04）**

- 能用密碼 SSH 登入，帳號有 `sudo` 權限，可以連到套件庫。
- 接下來需要三個值：**帳號、IP、SSH 指紋**。照下面的步驟取得。

#### 取得帳號、IP、指紋

**步驟 1：打開伺服器的主控台。** 也就是直接坐在那台機器前的畫面：虛擬機就打開 VMware（或 Hyper-V、VirtualBox）裡該虛擬機的視窗，用你安裝 Ubuntu 時建立的帳號密碼登入。桌面版再按 `Ctrl+Alt+T` 開終端機。

**步驟 2：在主控台依序輸入**

```bash
whoami
hostname -I
sudo ssh-keygen -E sha256 -lf /etc/ssh/ssh_host_ed25519_key.pub
```

| 指令 | 看到的內容（範例） | 要記下的部分 |
|---|---|---|
| `whoami` | `alice` | 帳號：整個字 |
| `hostname -I` | `192.168.1.20` | IP：有多個時，選和你的 Windows 同網段的那個 |
| `sudo ssh-keygen …` | `256 SHA256:AbC123…（共 43 個字）… root@ubuntu (ED25519)` | 指紋：從 `SHA256:` 開始，到下一個空白之前 |

`sudo` 會要求輸入密碼，打字時畫面不顯示是正常的。

如果第三個指令說找不到檔案，或之後 Windows 連不上，代表還沒裝 SSH 服務：

```bash
sudo apt update
sudo apt install -y openssh-server
```

**步驟 3：在 Windows 取得可以複製的指紋。** 主控台的文字通常不能直接複製，43 個字手打很容易錯。在 Windows 命令提示字元執行（換成剛才的 IP）：

```bat
ssh-keyscan -t ed25519 192.168.1.20 | ssh-keygen -lf -
```

沒有任何輸出時，改用：

```bat
ssh -v -o BatchMode=yes -o StrictHostKeyChecking=yes -o UserKnownHostsFile=NUL nobody@192.168.1.20 exit 2>&1 | findstr /C:"Server host key"
```

（第二個指令會登入失敗，這是預期的，只是為了讓它印出指紋。）

**步驟 4：比對。** Windows 上的指紋必須和主控台顯示的**完全相同**。相同就複製 Windows 的那一串使用；不同就停下來，代表連到的不是你的伺服器（常見原因是 IP 打錯）。

不要跳過主控台那一步：只用 Windows 查到的值，無法確認對方就是你的機器。

還原虛擬機快照後指紋不變；重灌系統後會變，要重新查一次。

**Windows**

- 要有「OpenSSH 用戶端」選用功能。
- 要有 `bin\windows\radiusctl.exe` 和 `bin\linux\x86_64\`。沒有的話看最後一節「自己編譯」。

## 2. 設定參數

**不需要編輯任何設定檔。** `config\` 底下的檔案產品不會讀取，連線資料用指令參數帶入一次：

| 參數 | 說明 | 必填 |
|---|---|---|
| `--host` | 伺服器 IP 或主機名稱 | 是 |
| `--username` | SSH 帳號 | 是 |
| `--fingerprint` | 上一步查到的指紋，以 `SHA256:` 開頭 | 是 |
| `--port` | SSH 埠，預設 22 | 否 |

程式會記在 `%LOCALAPPDATA%\RadiusServerKit\`，並產生一把只用於這台伺服器的 SSH 金鑰。

## 3. 一鍵部署

第一次：

```bat
provision.bat --confirm --host 伺服器IP --username 帳號 --fingerprint SHA256:指紋
```

之後（包括把虛擬機還原快照以後）：

```bat
provision.bat --confirm
```

- `sudo password:` 輸入一次，畫面不會顯示字元。
- 伺服器還不認得金鑰時，OpenSSH 會另外詢問 SSH 登入密碼。
- 依序執行 `enroll`、`check`、`deploy`、`status`、`lab-setup`、`lab-preflight`、`test`、`status`。
- 看到 `Installed and tested.` 就完成了。任何一步失敗會停下來，並列出沒執行的步驟；排除原因後重跑同一個指令。
- 第一次通常幾分鐘；套件鏡像慢時可能超過十分鐘。剛開機的 Ubuntu 在背景更新時，程式會等套件鎖。

正式主機不想裝實驗工具時，不要用 `provision.bat`，改成：

```bat
connect.bat --host 伺服器IP --username 帳號 --fingerprint SHA256:指紋
deploy.bat --confirm --interactive
status.bat
```

## 4. 本地網頁（在 Windows 上操作伺服器）

```bat
open_webui.bat
```

視窗會印出 `http://127.0.0.1:埠號/` 並打開瀏覽器。**這個命令視窗要保持開著**，關掉網頁就失效。只有本機能連。

1. 先確認畫面上 **SSH target** 的主機和指紋是你要的那台。
2. 在 **Action** 選操作。
3. 需要 `sudo` 的操作，填 **sudo password**（用完即丟，不儲存）。
4. 勾選 **I have reviewed the target and authorize this operation.**（唯讀操作不需要）。
5. 按 **Run operation**，在 **Operation output** 看結果。一次只能跑一個操作。

| 操作 | 作用 | sudo | 勾選確認 |
|---|---|---|---|
| `check` | 查看伺服器系統與監聽埠 | 否 | 否 |
| `status` | 服務健康狀態，正常是 `Health: PASS` | 否 | 否 |
| `deploy` / `update` | 安裝或更新產品 | 是 | 是 |
| `lab-preflight` | 檢查實驗工具是否齊全 | 是 | 否 |
| `lab-setup` | 安裝缺少的實驗工具 | 是 | 是 |
| `lab-direct` / `lab-wired` | 直接認證／有線 802.1X 實驗 | 是 | 是 |
| `test` | 上面兩個實驗一起跑 | 是 | 是 |
| `report` | 列出測試報告 | 是 | 否 |
| `repair` | 重啟服務並檢查監聽範圍 | 是 | 是 |
| `rollback` | 回到上一個版本的程式 | 是 | 是 |
| `uninstall` | 移除服務；保留資料、設定與套件 | 是 | 是 |
| `build-linux` | 在編譯主機上編譯 Linux 程式 | 否 | 是 |

`lab-wired-keep` 是保留實驗證據的版本。`lab-wireless`、`lab-clean`、`reset` 目前會回報 `BLOCKED`。

第一次連線（`connect`、`provision`）只能用命令列，做完回網頁按 **Refresh**。

同樣的操作也能用命令列，例如 `status.bat`、`test.bat --confirm --interactive`、`radius.bat report --interactive`。

## 5. 遠端網頁（伺服器自己的狀態頁，唯讀）

網頁只聽伺服器本機的 443，要透過 SSH 通道進去。

**步驟 1：開通道**（視窗保持開著，`Ctrl+C` 結束）

```bat
radius.bat tunnel
```

本機的 8443 被占用時：`radius.bat tunnel --local-port 9443`。

**步驟 2：開瀏覽器** `https://localhost:8443`

憑證是伺服器自己簽的，瀏覽器會警告。先核對指紋再繼續，兩邊要一樣：

```bash
sudo openssl x509 -in /etc/radiusserverkit/web.pem -noout -fingerprint -sha256
```

**步驟 3：登入。** 帳號是 `admin`。初始密碼這樣查：

```bash
sudo cat /etc/radiusserverkit/admin-initial-password
```

改密碼（改完刪掉初始密碼檔）：

```bash
sudo htpasswd -B /etc/radiusserverkit/web.htpasswd admin
sudo rm /etc/radiusserverkit/admin-initial-password
```

畫面顯示服務狀態、實驗工具是否齊全、測試報告。要做任何變更，回到本地網頁或命令列。

重新安裝（例如還原快照）後，憑證和密碼都會換新。

## 6. 常見問題

| 訊息 | 處理 |
|---|---|
| `sudo authentication failed` | sudo 密碼錯誤 |
| `sudo needs a password` | 命令列加 `--interactive`，或在網頁填密碼 |
| 指紋不符 | 不要略過。回伺服器主控台重新查指紋，確認連的是對的機器 |
| `Explicit confirmation required` | 命令列加 `--confirm` |
| `existing service packages detected` | 伺服器已裝有 FreeRADIUS、nginx 或 MariaDB；請用乾淨的 Ubuntu |
| `Profile changed. Refresh and review it` | 重新登記過主機，按 **Refresh** |
| `remote state unknown` | 連線中斷或逾時，伺服器上可能還在執行。等一下再跑 `status` |

## 7. 自己編譯

需要 Windows 的 Rust（MSVC）與 Visual Studio Build Tools，以及一台 Ubuntu 24.04 編譯主機（裝好 `build-essential` 和 Rust；可以就是部署用的那台）。

```bat
bootstrap.bat
build_release.bat
radius.bat connect --build-host --host 編譯主機IP --username 帳號 --fingerprint SHA256:指紋
build_release.bat --all
```

改過原始碼後要重跑 `build_release.bat --all`，否則部署會因為檔案和原始碼不一致而拒絕。

## 8. 指令速查（可直接貼上）

開發與驗收時實際用過的指令。自動化時由腳本提供密碼的地方，這裡改成由你輸入。

**先設定一次**（命令提示字元；換成你的值，怎麼取得見第 1 節。指紋整串貼上，例如 `set RSK_FP=SHA256:AbC123…`，不要保留「指紋」兩個字）

```bat
set RSK_HOST=伺服器IP
set RSK_USER=帳號
set RSK_FP=SHA256:指紋
```

**部署**

```bat
provision.bat --confirm --host %RSK_HOST% --username %RSK_USER% --fingerprint %RSK_FP%
provision.bat --confirm
deploy.bat --confirm --interactive
```

**檢查與測試**

```bat
radius.bat verify-release
status.bat
radius.bat check
radius.bat lab-preflight --interactive
radius.bat lab-setup --confirm --interactive
test.bat --confirm --interactive
radius.bat report --interactive
radius.bat repair --confirm --interactive
```

**不在終端機輸入密碼**（PowerShell，跳出視窗詢問；不要把密碼寫在指令裡）

```powershell
(Get-Credential -UserName 帳號 -Message sudo).GetNetworkCredential().Password | .\radius.bat deploy --confirm --sudo-password-stdin
```

**登入伺服器查看**

```bat
ssh -t %RSK_USER%@%RSK_HOST%
```

登入後可直接貼上：

```bash
systemctl is-active rsk-radius rsk-web rsk-nginx mariadb     # 四個 active
systemctl is-enabled rsk-radius rsk-web rsk-nginx mariadb    # 四個 enabled
ss -lntu                                                     # 除了 SSH，服務都只聽 127.0.0.1 / ::1
curl -sk -o /dev/null -w "%{http_code}\n" https://127.0.0.1/  # 未登入應為 401
curl -sk -u admin -o /dev/null -w "%{http_code}\n" https://127.0.0.1/   # 輸入網頁密碼，應為 200
ls -d /tmp/rsk-* ; ip netns list                             # 應沒有殘留
ls /usr/sbin/policy-rc.d                                     # 應回報不存在
sudo cat /etc/radiusserverkit/admin-initial-password
sudo openssl x509 -in /etc/radiusserverkit/web.pem -noout -fingerprint -sha256
sudo journalctl -u rsk-radius -u rsk-web -u rsk-nginx -n 50 --no-pager
```

部署卡在套件安裝時，查是誰佔著鎖（沒有輸出代表沒人佔用）：

```bash
sudo fuser -v /var/lib/dpkg/lock-frontend /var/lib/apt/lists/lock
```

**開網頁**

```bat
open_webui.bat
radius.bat tunnel
radius.bat tunnel --local-port 9443
```

**開發與打包**

```bat
build_release.bat --all
verify.bat
verify.bat --browser
package_source.bat
package_product.bat
```

`verify.bat` 需要 Node.js；`--browser` 另需 Playwright 與 Chromium（裝在版本庫以外，不是產品執行環境）：

```bat
npm install --prefix %TEMP%\rsk-pw playwright@1
npx --prefix %TEMP%\rsk-pw playwright install chromium
set NODE_PATH=%TEMP%\rsk-pw\node_modules
verify.bat --browser
```

Ubuntu 編譯主機上，在原始碼目錄：

```bash
cargo test --locked --workspace
bash tests/shell/run.sh
bash tests/test_manage_dispatch.sh
```

## 更多

- 已驗證與未驗證的項目、已知限制：[VALIDATION.md](VALIDATION.md)
- 完整說明：[../README.md](../README.md)

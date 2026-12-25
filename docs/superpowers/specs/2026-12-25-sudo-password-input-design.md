# sudo 密碼輸入（P-2）設計

日期：2026-12-25。依據：[CHATGPT_TO_CLAUDE_SUDO_DECISION_C_20261225.md](../../handoff/CHATGPT_TO_CLAUDE_SUDO_DECISION_C_20261225.md)。狀態：使用者已核准（2026-12-25）；下面「命令列」與「逾時」兩節在建置者檢查後修訂。

## 目的

讓需要 sudo 的動作能在三個介面完成：命令列、Studio、本機 WebUI。現在後兩者只用 `sudo -n`，在需要密碼的主機上做不了這些動作。

## 目標

- 命令列預設（依決議）：在終端機執行且未帶旗標時互動詢問；`--interactive` 效果相同。
- 命令列新增 `--sudo-password-stdin`，由受信任的呼叫端用 stdin 提供密碼。
- Studio 與本機 WebUI 新增遮罩密碼欄。
- 三者走同一套核心流程。
- 密碼只存在記憶體，用完清除。

## 不做

- 不儲存密碼，不接 Windows 認證管理員。
- 不改伺服器的 sudoers，不用 NOPASSWD 或 root SSH。
- 不加 GUI / WebUI 的取消按鈕。
- 不改遠端唯讀 WebUI（`rsk-server`）。
- 不處理 `config/targets.json`：產品程式不讀它（只讀使用者目錄的 `target.json` / `build-target.json`），打包腳本已排除。因此決議中的「舊明文設定警告與遷移」在產品內沒有對象。

## 做法比較

| 做法 | 取捨 | 結果 |
|---|---|---|
| 只做命令列 | 最小；Studio 不符合決議要求 | 未採用 |
| 命令列 + Studio | 密碼不經瀏覽器 | 未採用 |
| 三個介面 | 最方便；密碼會經瀏覽器與本機 HTTP | **使用者選定** |

## 核心介面（`rsk-core` / `rsk-deploy` / `rsk-ssh`）

`run_operation` 的 `interactive: bool` 改為認證方式：

```rust
pub enum SudoAuth {
    NonInteractive,          // sudo -n（現有預設）
    Interactive,             // 終端機詢問
    Password(SudoPassword),  // 呼叫端提供
}
```

`SudoPassword`：不實作 `Debug`、`Display`、`Serialize`、`Clone`；drop 時以 `zeroize` 清除（新增此相依套件）。不保證記憶體中沒有其他複本（作業系統、UI 元件、HTTP 緩衝區）。

建立時驗證，任一不符就拒絕：
1. 移除開頭的 UTF-8 BOM 與結尾的一個 `\r\n` 或 `\n`。
2. 不可為空。
3. 不超過 1024 bytes。
4. 不含其他換行或 NUL。

規則：
- 只有需要 sudo 的動作可以帶 `Password`；`check`、`status`、`report`、`build-linux` 帶了就報錯。
- 需要確認的動作仍要確認。確認檢查在讀取密碼與連線之前。
- SSH 主機指紋釘選不變，不符時不會送出密碼。

## 遠端執行

帶密碼時（deploy / update 的安裝步驟與所有管理動作）：

```text
ssh -T <host> env LC_ALL=C sudo -S -k -p '' -- [timeout --kill-after=60 1800] sh -c 'exec </dev/null; exec "$@"' sh bash <script> <args>
```

- 密碼加一個換行寫入 ssh 的 stdin，然後關閉。
- `-k`：忽略快取的授權，錯誤密碼不會因快取而看似成功。
- 內層 `sh` 先把 stdin 接到 `/dev/null`。即使主機免密碼、sudo 沒讀走密碼，遠端腳本也讀不到。
- 只送一次。sudo 讀到 EOF 即結束，沒有重試。
- 指令由固定動作名稱組成，沒有使用者可控的 shell 字串。
- 回傳的 stdout / stderr 中若出現密碼字串，以 `[redacted]` 取代。只處理 8 bytes 以上的密碼：太短的字串會出現在一般單字裡，遮蔽位置反而洩漏內容。
- 認證失敗回報固定訊息「sudo authentication failed」，結束碼非 0。

## 逾時

只套用在需要 sudo 的遠端指令（`NonInteractive` 與 `Password`）。非 sudo 指令與互動模式不變。

- 本機：超過 1900 秒就終止 `ssh` 子行程，回報「逾時，遠端狀態未知」，不得顯示成功。
- 遠端：只有 deploy / update 的安裝步驟包 `timeout --kill-after=60 1800`。安裝腳本收到 `TERM` 會還原舊版本。
- 管理動作（回滾、修復、實驗等）不做遠端強制終止：中途砍掉會留下未還原的連結或實驗用 namespace。
- **風險**：安裝在 `apt-get` 進行中逾時，套件資料庫可能需要人工修復。管理動作逾時後遠端可能仍在執行。

## 命令列

- 需要 sudo 的動作、沒帶任何旗標：stdin 與 stdout 都是終端機才用互動模式（否則提示會跑進檔案或管線）；其餘用 `sudo -n`（需要密碼時失敗並提示旗標）。
- `--sudo-password-stdin` 與 `--interactive` 互斥。
- 只有指定此旗標才讀 stdin；不因 stdin 被重導向而自動啟用。
- stdin 是終端機時拒絕（避免明碼顯示），提示改用 `--interactive`。
- 用在不需要 sudo 的動作時報錯。

PowerShell 使用範例（密碼不進指令列與歷史）：

```powershell
(Get-Credential -UserName sw -Message sudo).GetNetworkCredential().Password |
  .\radius.bat lab-preflight --sudo-password-stdin
```

Windows PowerShell 傳給程式的非 ASCII 字元可能被改寫；密碼含非 ASCII 字元時用 `--interactive` 或介面輸入。

## Studio

- 新增遮罩欄位「sudo password」。
- 按 Run 時取走欄位值並立刻清空。
- 欄位有值且動作需要 sudo：用 `Password`。
- 欄位空白：維持 `sudo -n`，需要密碼的主機會失敗並提示填寫欄位。
- 欄位有值但動作不需要 sudo：清空欄位，照常執行，不送密碼。

## 本機 WebUI

- 新增 `type="password"`、`autocomplete="new-password"` 欄位；送出後清空。
- 規則與 Studio 相同。
- 請求主體上限 4 KiB。
- 現有 Host、Origin、token 檢查不變。
- JSON 解析失敗時回固定訊息，不得回傳含原始內容的解析錯誤。
- 密碼不寫入工作狀態、日誌或任何回應。

**已知風險（使用者選定此做法時接受）**：密碼以明文經 `127.0.0.1` HTTP 傳給本機程式。本機的惡意程式、有權限的瀏覽器擴充套件可能讀到；瀏覽器也可能詢問是否儲存密碼。頁面上要寫明。

## 驗收

自動測試（用假密碼與假行程，不連主機）：
- 密碼驗證：空、超長、多行、NUL、CRLF、BOM。
- 旗標互斥、非 sudo 動作、stdin 為終端機、缺少確認。
- 遠端指令字串不含密碼。
- 逾時會終止子行程且不回報成功。
- WebUI：錯誤的 token、超大主體、格式錯誤的 JSON 不外洩內容。
- 介面的「欄位是否送出密碼」判斷。

實機（192.168.88.128）：
- 命令列自動模式成功：`lab-preflight`，再做一次 `deploy`。使用您先前授權我讀取的實驗機密碼（`config/targets.json`），經 stdin 傳入，不顯示、不進指令列或文件。
- 錯誤與空密碼失敗（用假密碼）。
- 免密碼情境下腳本讀不到 stdin：用單元測試驗指令結構，不改伺服器的 sudoers。
- 互動部署路徑與直接 / 有線 lab 回歸。
- Studio 與 WebUI 的成功輸入由您操作。
- 兩個打包腳本產出的壓縮檔不含目標設定檔與密碼。

## 留給實作者

檔案切分、函式命名、錯誤訊息用字、介面版面、逾時程式的寫法（不新增非同步相依）。

# AI 代理協作方法

下面的做法不需要安裝任何技能檔，把提示文字貼給代理就能用。

## 除錯：先找根因

```text
遇到這個問題先不要改程式。依序：
1. 完整讀錯誤訊息並穩定重現。
2. 看最近的 diff 與設定變更。
3. 在每個元件邊界蒐集輸入輸出，找出壞在哪一層。
4. 寫下一個假設「根因是 X，因為 Y」，用最小改動驗證。
同一問題修三次沒好，停下來和我討論架構。
```

## 測試驅動

```text
每個功能或修正：先寫一個失敗的測試並執行給我看它為何失敗，
再寫最少的程式讓它通過，最後跑整個專案的測試。
看到任何紅燈都要在回報中列出，包含不是你造成的。
```

## 獨立審查

開一個沒有開發對話紀錄的子代理，只給需求與 diff：

```bash
git diff <BASE_SHA>..<HEAD_SHA>
```

```text
你是程式審查者。需求：<需求>。請審查 <BASE_SHA>..<HEAD_SHA>。
特別檢查：失敗路徑、權限與對外暴露、不可能失敗的測試。
只回報能舉出具體輸入與錯誤結果的問題，分 Critical / Important / Minor。
不要修改檔案。
```

審查之後又改的程式若沒有再審，報告要寫明。

## 讓另一個代理審查（Codex CLI）

給它一份只含版控檔案的副本，本機的帳密設定檔就不會被讀到：

```bash
git clone --no-hardlinks --branch <branch> <repo> /tmp/review
cd /tmp/review && codex exec -s read-only -o review.md - < prompt.txt
```

提示中指定範圍（`git diff A B`）、需求文件、要特別檢查的失敗路徑，並要求只回報能舉出具體輸入與錯誤結果的問題。收到後逐項對原始碼核對：審查者也會看錯。把修正和反駁寫回去請它確認，最後要它明確回答是否同意部署。

## 跨 AI 交接

用版控裡的檔案交接，不靠對話紀錄。範本：

```markdown
# 交接：<專案> <日期>
## 候選版本
commit、分支、是否已 push
## 結果
| 關卡 | PASS / PARTIAL / NOT_RUN | 證據 |
## 審查意見逐項回應
| 意見 | 已修 / 未做 | 原因 |
## 限制
沒跑的路徑、沒驗的工具鏈
## PROPOSED（待審查，未實作）
## 需要人操作的項目
```

交接文件不放私鑰、密碼、shared secret、未清理的 PCAP、真實環境的 IP 與身分。

## Commit 紀律

```bash
git switch -c <work-branch>
git status --short                 # 先看清楚有什麼
git add path/to/file               # 指名檔案，不用 git add .
git commit -m "fix: ..."           # 一個階段一個 commit
git log --oneline -10
```

不用 `reset --hard`、`clean -fd`、force push；不主動 push。

### `.gitignore` 建議

```gitignore
config/target.json
config/targets.json
known_hosts_deploy
*.pcap
*.key
.ai-bridge/
```

## 給代理的專案規則（放進 `CLAUDE.md` 或 `AGENTS.md`）

```markdown
- 可以自己做：讀程式、改工作分支、跑測試、在指定的實驗機部署、本機 commit。
- 要先問：push、發佈、解除安裝或重置、無法復原的 VM 操作、改變認證方式。
- 不做：為了繞過問題而下放 root 權限給 Web UI、關閉 SSH 或憑證驗證。
- 重大架構變更記為 PROPOSED，不直接實作。
- 給使用者的操作步驟一律寫完整指令（含必要參數）。
- 沒跑的項目寫 NOT_RUN。
```

## 密碼處理

優先讓使用者在自己的終端機輸入（`ssh -t host sudo ...`）。若由程式代送，只走 stdin：

```python
import getpass, shlex, subprocess

host, command = "ubuntu@192.0.2.10", "id -u"
password = getpass.getpass("sudo password: ")
subprocess.run(
    ["ssh", "-T", host, "sudo -S -p '' bash -c " + shlex.quote(command)],
    input=(password + "\n").encode(),
    check=True,
)
```

密碼不進 argv、環境變數、暫存檔、shell history、文件或版控。

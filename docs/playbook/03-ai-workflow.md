# AI 代理協作方法

## 用到的技能

技能檔放在 `.claude/skills/`，為第三方來源；要搬到別的專案前先確認授權。

| 技能 | 用途 | 這次的效果 |
|---|---|---|
| systematic-debugging | 沒找到根因前不修 | 回滾回報成功但仍對外監聽的問題，先重現再修 |
| test-driven-development | 先寫失敗測試 | 回滾、中斷安裝、架構檢查的修正都有紅綠紀錄 |
| requesting-code-review | 派獨立子代理審查，只給需求與 diff | 找出「負向案例不可能失敗」等問題 |

審查者不拿開發過程的對話紀錄，才不會沿用作者的假設。**審查之後新增的修改，沒有再審就要寫明。**

另有 brainstorming、writing-plans、executing-plans、verification-before-completion，這次沒有逐一正式呼叫。

## 跨 AI 交接

本專案在 Claude 與 ChatGPT 之間用檔案交接（`docs/handoff/`）：

- `CHATGPT_TO_CLAUDE_*.md`：審查意見與放行條件。
- `CLAUDE_TO_CHATGPT_CURRENT.md`：現況、證據、限制、提案。

有效的做法：

- 審查意見逐項回應：已修、未做、為什麼。
- 重大架構變更記為 `PROPOSED`，不直接實作。
- 審查意見分批（A：代理可獨立完成；B：需要人操作）。
- 交接文件不放私鑰、密碼、NAS shared secret、SSH host private key、未清理的 PCAP、真實環境的 IP 與身分。

## Commit 紀律

- 一個階段一個 commit，訊息用 `feat:` / `fix:` / `docs:` / `test:` / `chore:`。
- 用明確的檔名 `git add`，不用 `git add .`。
- 不用 `reset --hard`、`clean -fd`、force push；不主動 push。
- 在工作分支開發，不動主分支。

## 授權邊界

代理可以自己做：讀程式、改分支、跑測試、在指定的實驗 VM 部署、本機 commit。

要先問過人：push、發佈版本、解除安裝或重置、任何無法復原的 VM 操作、改變認證方式。

不做：為了繞過問題而下放 root 權限給 Web UI、關閉 SSH 或憑證驗證。

## 密碼處理

- 優先讓使用者在自己的終端機輸入。
- 若代理必須代輸入，只走 stdin，不顯示、不寫進指令列或文件。

```python
# 密碼由 ssh stdin 交給 sudo -S；不出現在 argv 或輸出
sudo("sudo -S -p '' bash -c " + quote(script), (password + "\n").encode())
```

## 代理專案設定

`CLAUDE.md`、`AGENTS.md` 放專案規則；`.gitignore` 排除本機橋接資料（例如 `.ai-bridge/`）與含帳密的設定檔。

@echo off
setlocal
cd /d "%~dp0"
call "%~dp0bootstrap.bat"
if errorlevel 1 exit /b %errorlevel%
if not exist Cargo.lock (
    echo BLOCKED: Cargo.lock missing. Restore the committed lockfile.
    exit /b 2
)
where node >nul 2>nul
if errorlevel 1 (
    echo NOT_RUN: WebUI and script checks need Node.js; running Rust tests only.
    cargo test --locked --workspace
) else (
    node tests\run.js %*
)
exit /b %errorlevel%

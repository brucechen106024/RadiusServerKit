@echo off
setlocal
cd /d "%~dp0"
call "%~dp0bootstrap.bat"
if errorlevel 1 exit /b %errorlevel%
if not exist Cargo.lock (
    echo BLOCKED: Cargo.lock missing. Restore the committed lockfile.
    exit /b 2
)
set "HAVE_NODE=1"
where node >nul 2>nul
if errorlevel 1 set "HAVE_NODE="
if defined HAVE_NODE node tests\run.js %*
if defined HAVE_NODE exit /b %errorlevel%
if not "%~1"=="" echo BLOCKED: "%~1" needs Node.js.
if not "%~1"=="" exit /b 2
echo NOT_RUN: WebUI and script checks need Node.js; running Rust tests only.
cargo test --locked --workspace
exit /b %errorlevel%

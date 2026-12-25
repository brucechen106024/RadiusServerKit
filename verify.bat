@echo off
setlocal
cd /d "%~dp0"
call "%~dp0bootstrap.bat"
if errorlevel 1 exit /b %errorlevel%
if not exist Cargo.lock (
    echo BLOCKED: Cargo.lock missing. Restore the committed lockfile.
    exit /b 2
)
cargo test --locked --workspace --exclude radiusstudio
if errorlevel 1 exit /b %errorlevel%
cargo check --locked -p radiusstudio
exit /b %errorlevel%

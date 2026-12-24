@echo off
setlocal
cd /d "%~dp0"
call "%~dp0bootstrap.bat"
if errorlevel 1 exit /b %errorlevel%
if exist Cargo.lock (
    cargo test --locked --workspace --exclude radiusstudio
) else (
    cargo test --workspace --exclude radiusstudio
)
if errorlevel 1 exit /b %errorlevel%
cargo check -p radiusstudio
exit /b %errorlevel%

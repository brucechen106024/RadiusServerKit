@echo off
setlocal
cd /d "%~dp0"
if not exist Cargo.lock (
  echo BLOCKED: Cargo.lock missing.
  exit /b 2
)
set /p VER=<VERSION
set "OUT=..\RadiusServerKit-v%VER%-Rust-source.zip"
set "PENDING=..\RadiusServerKit-v%VER%-Rust-source-pending.zip"
set "EXAMPLE="
if exist "config\targets.example.json" set "EXAMPLE=config/targets.example.json"
"%SystemRoot%\System32\tar.exe" --exclude=target.json --exclude=targets.json --exclude=*.key --exclude=*.pem --exclude=*.pcap --exclude=*.p12 -a -cf "%PENDING%" Cargo.toml Cargo.lock VERSION README.md crates apps webui docs scripts tests *.bat radius.ps1 radius.sh %EXAMPLE%
if errorlevel 1 (
  del /q "%PENDING%" 2>nul
  exit /b 1
)
move /y "%PENDING%" "%OUT%" >nul
exit /b %errorlevel%

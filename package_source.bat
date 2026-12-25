@echo off
setlocal
cd /d "%~dp0"
set /p VER=<VERSION
set "OUT=..\RadiusServerKit-v%VER%-Rust-source.zip"
if exist Cargo.lock (
  "%SystemRoot%\System32\tar.exe" --exclude=target.json --exclude=targets.json -a -cf "%OUT%" Cargo.toml Cargo.lock VERSION README.md crates apps webui docs config scripts tools tests *.bat radius.ps1 radius.sh
) else (
  "%SystemRoot%\System32\tar.exe" --exclude=target.json --exclude=targets.json -a -cf "%OUT%" Cargo.toml VERSION README.md crates apps webui docs config scripts tools tests *.bat radius.ps1 radius.sh
)
exit /b %errorlevel%

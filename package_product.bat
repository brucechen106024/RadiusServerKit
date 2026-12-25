@echo off
setlocal
cd /d "%~dp0"
set /p VER=<VERSION
if not exist bin\windows\radiusctl.exe exit /b 2
if not exist bin\windows\radiusstudio.exe exit /b 2
bin\windows\radiusctl.exe verify-release
if errorlevel 1 exit /b %errorlevel%
set "OUT=..\RadiusServerKit-v%VER%-Rust-product.zip"
set "PENDING=..\RadiusServerKit-v%VER%-Rust-product-pending.zip"
set "EXAMPLE="
if exist "config\targets.example.json" set "EXAMPLE=config/targets.example.json"
"%SystemRoot%\System32\tar.exe" --exclude=target.json --exclude=targets.json --exclude=*.key --exclude=*.pem --exclude=*.pcap --exclude=*.p12 -a -cf "%PENDING%" VERSION README.md bin/windows/radiusctl.exe bin/windows/radiusstudio.exe bin/linux/x86_64/rsk-server bin/linux/x86_64/rsk-helper bin/linux/x86_64/Cargo.lock bin/linux/x86_64/manifest.json scripts docs radius.bat open_webui.bat open_studio.bat connect.bat deploy.bat status.bat test.bat update.bat rollback.bat repair.bat reset.bat uninstall.bat %EXAMPLE%
if errorlevel 1 (
  del /q "%PENDING%" 2>nul
  exit /b 1
)
move /y "%PENDING%" "%OUT%" >nul
exit /b %errorlevel%

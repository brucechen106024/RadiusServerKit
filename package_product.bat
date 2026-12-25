@echo off
setlocal
cd /d "%~dp0"
set /p VER=<VERSION
if not exist bin\windows\radiusctl.exe exit /b 2
if not exist bin\windows\radiusstudio.exe exit /b 2
if not exist bin\linux\x86_64\manifest.json exit /b 2
if not exist bin\linux\x86_64\rsk-server exit /b 2
if not exist bin\linux\x86_64\rsk-helper exit /b 2
"%SystemRoot%\System32\tar.exe" --exclude=target.json --exclude=targets.json -a -cf "..\RadiusServerKit-v%VER%-Rust-product.zip" VERSION README.md bin\windows bin\linux\x86_64 scripts docs config radius.bat open_webui.bat open_studio.bat connect.bat deploy.bat status.bat test.bat update.bat rollback.bat repair.bat reset.bat uninstall.bat
exit /b %errorlevel%

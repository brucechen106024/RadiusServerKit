@echo off
setlocal
cd /d "%~dp0"
if not exist bin\windows\radiusctl.exe (
    echo Run build_release.bat first.
    exit /b 2
)
bin\windows\radiusctl.exe %*
exit /b %errorlevel%

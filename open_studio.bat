@echo off
setlocal
cd /d "%~dp0"
if not exist bin\windows\radiusstudio.exe (
    echo Run build_release.bat first.
    exit /b 2
)
start "" bin\windows\radiusstudio.exe

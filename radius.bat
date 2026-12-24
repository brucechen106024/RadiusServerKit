@echo off
setlocal
cd /d "%~dp0"
if not exist ".venv\Scripts\python.exe" (
    echo Run bootstrap.bat first.
    exit /b 1
)
".venv\Scripts\python.exe" radius.py %*
exit /b %errorlevel%

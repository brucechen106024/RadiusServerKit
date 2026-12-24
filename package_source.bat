@echo off
cd /d "%~dp0"
if exist ".venv\Scripts\python.exe" (
  ".venv\Scripts\python.exe" tools\package_source.py
) else (
  python tools\package_source.py
)
exit /b %errorlevel%

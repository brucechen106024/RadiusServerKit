@echo off
setlocal enabledelayedexpansion
cd /d "%~dp0"
set "FAILED=0"
for %%A in (check status lab-preflight lab-direct lab-wired) do (
  call "%~dp0radius.bat" %%A --confirm --interactive
  if errorlevel 1 set "FAILED=1"
)
if /i "%~1"=="--full" (
  call "%~dp0radius.bat" lab-wireless --confirm --interactive
  if errorlevel 1 set "FAILED=1"
) else (
  echo Baseline suite excludes wireless. Use --full to include the currently BLOCKED wireless gate.
)
call "%~dp0radius.bat" report
if errorlevel 1 set "FAILED=1"
if "%FAILED%"=="1" (
  echo FAIL or BLOCKED: review actual reports. Do not claim completed scope.
  exit /b 1
)
echo Remote selected suite passed; advanced feature gates are separate.

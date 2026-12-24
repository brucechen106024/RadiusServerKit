@echo off
setlocal
cd /d "%~dp0"
call "%~dp0bootstrap.bat"
if errorlevel 1 exit /b %errorlevel%
if exist Cargo.lock (
    cargo build --locked --release -p radiusctl -p radiusstudio
) else (
    cargo build --release -p radiusctl -p radiusstudio
)
if errorlevel 1 exit /b %errorlevel%
if not exist bin\windows mkdir bin\windows
copy /y target\release\radiusctl.exe bin\windows\radiusctl.exe >nul
if errorlevel 1 exit /b %errorlevel%
copy /y target\release\radiusstudio.exe bin\windows\radiusstudio.exe >nul
if errorlevel 1 exit /b %errorlevel%
if /i "%~1"=="--all" (
    bin\windows\radiusctl.exe build-linux --confirm
    if errorlevel 1 exit /b 1
)
echo Windows build complete. Use build_release.bat --all after enrolling the Ubuntu 24.04 build host.

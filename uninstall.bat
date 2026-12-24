@echo off
call "%~dp0radius.bat" uninstall %*
exit /b %errorlevel%

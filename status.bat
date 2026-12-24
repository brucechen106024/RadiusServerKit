@echo off
call "%~dp0radius.bat" status %*
exit /b %errorlevel%

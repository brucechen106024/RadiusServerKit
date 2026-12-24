@echo off
call "%~dp0radius.bat" reset %*
exit /b %errorlevel%

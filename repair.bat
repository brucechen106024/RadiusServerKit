@echo off
call "%~dp0radius.bat" repair %*
exit /b %errorlevel%

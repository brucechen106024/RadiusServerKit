@echo off
call "%~dp0radius.bat" connect %*
exit /b %errorlevel%

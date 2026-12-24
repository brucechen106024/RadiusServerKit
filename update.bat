@echo off
call "%~dp0radius.bat" update %*
exit /b %errorlevel%

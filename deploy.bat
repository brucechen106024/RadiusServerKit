@echo off
call "%~dp0radius.bat" deploy %*
exit /b %errorlevel%

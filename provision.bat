@echo off
call "%~dp0radius.bat" provision %*
exit /b %errorlevel%

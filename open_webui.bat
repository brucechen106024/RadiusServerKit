@echo off
call "%~dp0radius.bat" webui %*
exit /b %errorlevel%

@echo off
call "%~dp0radius.bat" rollback %*
exit /b %errorlevel%

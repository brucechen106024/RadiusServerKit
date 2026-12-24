@echo off
call "%~dp0radius.bat" test %*
exit /b %errorlevel%

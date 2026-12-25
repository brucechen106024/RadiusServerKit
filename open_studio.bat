@echo off
rem Compatibility entry point; no separate native GUI.
call "%~dp0open_webui.bat" %*
exit /b %errorlevel%

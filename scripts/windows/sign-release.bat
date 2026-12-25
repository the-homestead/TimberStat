@echo off
rem Signs the draft release that GitHub built. It does not publish it.
rem   sign-release.bat 0.5.0 [path to the private key]
setlocal
set "PATH=%PATH%;%LOCALAPPDATA%\Microsoft\WinGet\Links"
if "%~1"=="" (
    echo Usage: sign-release.bat VERSION [KEY]
    exit /b 2
)
set "KEY=%~2"
if not defined KEY set "KEY=%USERPROFILE%\timberstat-signing\update-key.key"
if not exist "%KEY%" (
    echo No private key at "%KEY%".
    exit /b 1
)
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0..\..\tools\sign-release.ps1" -Version "%~1" -Key "%KEY%"
exit /b %ERRORLEVEL%

@echo off
rem Opens a pull request that adds a published release to winget. This is public.
rem It works once HomesteadSystems.TimberStat has been accepted; see "winget" in RELEASE.md.
rem   winget-update.bat 0.5.0
setlocal
set "PATH=%PATH%;%LOCALAPPDATA%\Microsoft\WinGet\Links"
if "%~1"=="" (
    echo Usage: winget-update.bat VERSION
    exit /b 2
)
where wingetcreate >nul 2>nul || (
    echo wingetcreate is missing. Run scripts\windows\setup.bat release
    exit /b 1
)
echo This opens a public pull request on microsoft/winget-pkgs for TimberStat %~1.
choice /m "Continue"
if errorlevel 2 exit /b 1
wingetcreate update HomesteadSystems.TimberStat --version "%~1" --urls "https://github.com/the-homestead/TimberStat/releases/download/v%~1/TimberStat-%~1-windows-x64-setup.exe|x64" "https://github.com/the-homestead/TimberStat/releases/download/v%~1/TimberStat-%~1-windows-arm64-setup.exe|arm64" --submit
exit /b %ERRORLEVEL%

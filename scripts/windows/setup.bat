@echo off
rem Sets up this clone: installs Lefthook and turns the git hooks on.
rem   setup.bat           for everyone
rem   setup.bat release   also installs the tools that releases need
setlocal
cd /d "%~dp0..\.." || exit /b 1
rem winget puts new programs here; a window that is already open may not have it on PATH.
set "PATH=%PATH%;%LOCALAPPDATA%\Microsoft\WinGet\Links"

if not "%~1"=="" if /i not "%~1"=="release" (
    echo Usage: setup.bat [release]
    exit /b 2
)

where cargo >nul 2>nul || (
    echo Rust is missing. Install it from https://rustup.rs, open a new terminal and run this again.
    exit /b 1
)

call :winget lefthook evilmartians.lefthook || exit /b 1
if /i "%~1"=="release" (
    call :winget gh GitHub.cli || exit /b 1
    call :winget minisign jedisct1.minisign || exit /b 1
    call :winget wingetcreate Microsoft.WingetCreate || exit /b 1
    call :cargo cargo-release || exit /b 1
    call :cargo git-cliff || exit /b 1
    call :cargo cargo-deny || exit /b 1
)

lefthook install || exit /b 1
echo.
echo Done. The git hooks are on. "lefthook uninstall" turns them off.
exit /b 0

:winget
where %1 >nul 2>nul && echo %1 is already installed. && exit /b 0
echo Installing %1...
winget install --id %2 -e --source winget || (
    echo Could not install %1.
    exit /b 1
)
exit /b 0

:cargo
where %1 >nul 2>nul && echo %1 is already installed. && exit /b 0
echo Installing %1...
cargo install --locked %1 || (
    echo Could not install %1.
    exit /b 1
)
exit /b 0

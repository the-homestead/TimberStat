@echo off
rem Prepares a release: runs the checks, then lets cargo-release bump the version, write the
rem changelog, commit and tag. It asks before it changes anything, and it never pushes.
setlocal
cd /d "%~dp0..\.." || exit /b 1

for %%T in (cargo-release git-cliff) do where %%T >nul 2>nul || (
    echo %%T is missing. Run scripts\windows\setup.bat release
    exit /b 1
)
set "BRANCH="
for /f "delims=" %%B in ('git branch --show-current') do set "BRANCH=%%B"
if not "%BRANCH%"=="main" (
    echo Releases are made from main, and this is "%BRANCH%".
    exit /b 1
)
for /f "delims=" %%S in ('git status --porcelain') do (
    echo Commit or set aside your changes first.
    exit /b 1
)
set "NEXT="
for /f "delims=" %%V in ('git cliff --bumped-version') do set "NEXT=%%V"
if not defined NEXT (
    echo git-cliff could not work out the next version.
    exit /b 1
)
set "NEXT=%NEXT:v=%"
git rev-parse -q --verify "refs/tags/v%NEXT%" >nul && (
    echo v%NEXT% is already tagged, so there is nothing new to release.
    exit /b 1
)

echo Next version: %NEXT%
call "%~dp0check.bat" || exit /b 1
cargo release %NEXT% --execute || exit /b 1
rem Answering no to cargo-release also ends without an error.
git rev-parse -q --verify "refs/tags/v%NEXT%" >nul || (
    echo Nothing was released.
    exit /b 1
)

echo.
echo v%NEXT% is ready on this computer. To start the release build on GitHub:
echo   git push origin main --follow-tags
echo When the build has finished:
echo   scripts\windows\sign-release.bat %NEXT%
exit /b 0

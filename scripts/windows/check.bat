@echo off
rem Runs the checks that CI runs. Stops at the first one that fails.
setlocal
cd /d "%~dp0..\.." || exit /b 1
rem The archive tests run gzip. Git for Windows has one, but does not put it on PATH.
where gzip >nul 2>nul || for /f "delims=" %%G in ('git --exec-path') do set "PATH=%PATH%;%%~fG\..\..\..\usr\bin"
where gzip >nul 2>nul || (
    echo gzip is missing, and the archive tests need it. It comes with Git for Windows.
    exit /b 1
)

echo == Formatting
cargo fmt --all -- --check || (
    echo Run "cargo fmt --all" to fix this.
    exit /b 1
)
echo == Clippy
cargo clippy --workspace --all-targets --locked -- -D warnings || exit /b 1
echo == Tests
cargo test --workspace --locked || exit /b 1
echo == Dependencies
where cargo-deny >nul 2>nul
if errorlevel 1 (
    echo Skipped: cargo-deny is not installed. Get it with "cargo install --locked cargo-deny".
) else (
    cargo deny check || exit /b 1
)
echo.
echo All checks that ran passed.
exit /b 0

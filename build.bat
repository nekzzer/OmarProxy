@echo off
cd /d "%~dp0"

cargo build --release
if errorlevel 1 (
    echo Build failed
    pause
    exit /b 1
)

taskkill /im omarproxy.exe /f >nul 2>&1

if "%OMAR_LISTEN%"=="" set OMAR_LISTEN=0.0.0.0:25565
echo OmarProxy: %OMAR_LISTEN%
target\release\omarproxy.exe
pause

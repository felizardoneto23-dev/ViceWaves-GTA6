@echo off
setlocal
chcp 65001 >nul
title Atualizador ViceWaves - Mod de Radio GTA VI
echo ============================================================
echo   ViceWaves - Atualizador Automatico (GitHub Releases)
echo ============================================================
echo.
rem Tudo dentro de um bloco so: o cmd le o bloco inteiro antes de rodar, entao o atualizador pode
rem trocar este proprio arquivo sem embaralhar as linhas seguintes.
(
    if exist "%~dp0scripts\vicewaves_updater.ps1" (
        powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\vicewaves_updater.ps1" -Target "%~dp0."
    ) else (
        powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0tools\update-vicewaves.ps1"
    )
    echo.
    pause
    exit /b
)

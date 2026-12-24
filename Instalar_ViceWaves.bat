@echo off
setlocal
chcp 65001 >nul
title Instalador ViceWaves - Radio Customizada para GTA VI
echo ============================================================
echo   ViceWaves - Instalador Automatico (1 Clique)
echo ============================================================
echo.
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0tools\install-vicewaves.ps1" -Target "%~1"
echo.
if errorlevel 1 (
    echo [!] A instalacao nao foi concluida. Leia a mensagem acima.
) else (
    echo [OK] Tudo pronto! Voce ja pode fechar esta janela e abrir o GTA VI.
)
echo.
pause

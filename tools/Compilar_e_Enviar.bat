@echo off
chcp 65001 >nul
title ViceWaves - compilar, instalar e enviar
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0tudo-em-um.ps1"
echo.
pause

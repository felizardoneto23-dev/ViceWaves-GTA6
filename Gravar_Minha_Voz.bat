@echo off
chcp 65001 >nul
setlocal
cd /d "%~dp0"

if not exist "tools\.venv\Scripts\python.exe" (
    echo [ERRO] Ambiente GPU tools\.venv nao encontrado.
    pause
    exit /b 1
)

echo ====================================================================
echo   ViceWaves - Gravador Fifine + Clonagem de Voz na RTX 4060
echo   (Modo livre: fale no seu ritmo e aperte ENTER quando terminar)
echo ====================================================================
echo.
"tools\.venv\Scripts\python.exe" "tools\voice_clone.py" --record --out "tools\minha_voz_ref.wav"
if errorlevel 1 (
    echo.
    echo [ERRO] Falha ao gravar sua voz. Confira o microfone e tente novamente.
    pause
    exit /b 1
)

echo.
set /p GERAR_DEMO="Quer gerar 3 vinhetas de teste com a SUA VOZ CLONADA na RTX 4060 agora? (S/N): "
if /i "%GERAR_DEMO%"=="S" (
    echo.
    echo Gerando vinhetas na sua placa de video... (primeira vez baixa o modelo neural PT-BR)
    "tools\.venv\Scripts\python.exe" "tools\voice_clone.py" --demo-clone --ref "tools\minha_voz_ref.wav"
    if errorlevel 1 (
        echo [ERRO] Falha ao gerar as vinhetas clonadas.
        pause
        exit /b 1
    )
    echo.
    echo [OK] Prontinho! Abrindo a pasta das vinhetas clonadas para voce ouvir...
    explorer "C:\Jogos_C\GTA_VI_Vodka\scripts\vicewaves_stations\.preview_vinhetas_clone"
)

echo.
pause

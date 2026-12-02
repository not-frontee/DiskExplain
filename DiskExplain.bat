@echo off
chcp 65001 >nul
title DiskExplain - анализ диска
cd /d "%~dp0"

rem Что анализировать: можно перетащить папку или диск на этот файл. По умолчанию C:
set "TARGET=%~1"
if "%TARGET%"=="" set "TARGET=C:"

rem Ищем настоящий Python. Заглушку "python" из Microsoft Store (открывает магазин) пропускаем:
rem она не проходит проверку "python -c".
set "PY="
py -3 -c "import sys" >nul 2>nul && set "PY=py -3"
if not defined PY python -c "import sys" >nul 2>nul && set "PY=python"
if not defined PY goto nopython

%PY% "%~dp0diskexplain.py" "%TARGET%"
goto done

:nopython
echo.
echo  Python 3 не найден.
echo  Скачайте его с https://www.python.org/downloads/
echo  При установке отметьте галочку "Add python.exe to PATH", затем запустите этот файл снова.

:done
echo.
pause

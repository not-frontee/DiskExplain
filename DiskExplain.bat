@echo off
chcp 65001 >nul
title DiskExplain
cd /d "%~dp0"

rem What to analyze: drag a folder or drive onto this file. Default: C:
set "TARGET=%~1"
if "%TARGET%"=="" set "TARGET=C:"

rem Find a real Python. The Microsoft Store "python" stub (opens the Store)
rem fails the "python -c" check and is skipped.
set "PY="
py -3 -c "import sys" >nul 2>nul && set "PY=py -3"
if not defined PY python -c "import sys" >nul 2>nul && set "PY=python"
if not defined PY goto nopython

%PY% "%~dp0diskexplain.py" "%TARGET%"
goto done

:nopython
echo.
echo  Python 3 was not found.
echo  Download it from https://www.python.org/downloads/
echo  During setup tick "Add python.exe to PATH", then run this file again.
echo.
echo  Python 3 не найден.
echo  Скачайте его с https://www.python.org/downloads/
echo  При установке отметьте галочку "Add python.exe to PATH", затем запустите этот файл снова.

:done
echo.
pause

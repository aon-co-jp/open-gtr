@echo off
set "PYTHONPATH=%~dp0;%PYTHONPATH%"
python -m open_sandbox.diagnostics %*

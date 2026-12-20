@echo off
setlocal DisableDelayedExpansion
set "PSTACK_NODE="
for %%I in (node.exe) do set "PSTACK_NODE=%%~$PATH:I"
if not defined PSTACK_NODE (echo Node.js is required 1>&2 & exit /b 127)
"%PSTACK_NODE%" "%~dp0worktree-audit.mjs" %*
exit /b %errorlevel%

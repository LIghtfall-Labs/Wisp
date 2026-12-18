@echo off
rem Usage: run [example] [port]   e.g. run showcase 3001
set "PATH=%PATH%;%USERPROFILE%\.cargo\bin"
set "EX=%~1"
if "%EX%"=="" set "EX=showcase"
set "PORT=%~2"
if "%PORT%"=="" set "PORT=8080"
cargo run -q --release --manifest-path "%~dp0wispc\Cargo.toml" -- run "%~dp0examples\%EX%\app.wsp" --port %PORT%

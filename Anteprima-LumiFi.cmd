@echo off
rem Doppio clic: ricompila LumiFi in fretta (profilo "preview") e lo apre. Per provare le modifiche
rem mentre si lavora; non scarica aggiornamenti. Per la versione vera usa Avvia-LumiFi.cmd.
cd /d "%~dp0"
echo Compilo l'anteprima di LumiFi (la prima volta ci vuole un po^, poi pochi secondi)...
cargo run --profile preview -p lumifi
if errorlevel 1 pause

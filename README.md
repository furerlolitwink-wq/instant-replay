# Instant Replay

Приложение для Windows сохраняет последние 15–60 секунд игры с выбранного монитора в один MP4. Поддерживает системный звук, выбор качества и глобальную горячую клавишу. Запись идёт в кольцевой буфер во временной папке.

## Запуск

1. Запустите `instant-replay.exe` из папки с правом записи. FFmpeg уже встроен в собранный EXE.
2. Выберите монитор, длительность и качество, затем запустите запись.
3. Дождитесь заполнения буфера и нажмите **Alt+F10**. Клип появится в `clips` рядом с EXE. Сочетание можно изменить в окне приложения.

По умолчанию используется AMD AMF. Для NVIDIA или Intel скопируйте `config.example.toml` в `config.toml` рядом с EXE и укажите соответственно `h264_nvenc` или `h264_qsv` в `encoder`. Если файл уже существует, измените только этот параметр. Перезапустите приложение.

## Сборка из исходников

Нужны Windows 10/11 x64, видеокарта с аппаратным H.264 и актуальным драйвером, [Rustup](https://rustup.rs/), [MinGW-w64](https://www.mingw-w64.org/) с `gcc` в `PATH` и [статическая сборка FFmpeg для Windows](https://ffmpeg.org/download.html#build-windows) с `ddagrab`, AAC и нужным H.264-кодировщиком. Для AMD также нужен фильтр `vpp_amf`.

В PowerShell из корня проекта. Для MinGW используйте пути без кириллицы к проекту и Rust. Укажите целевую платформу явно, чтобы Cargo отдельно собирал вспомогательные инструменты и приложение:

```powershell
$toolchain = 'stable-x86_64-pc-windows-gnu'
rustup toolchain install $toolchain
$sysroot = rustup run $toolchain rustc --print sysroot
$env:Path = "$sysroot\lib\rustlib\x86_64-pc-windows-gnu\bin\gcc-ld;$env:Path"
$env:INSTANT_REPLAY_FFMPEG = (Get-Command ffmpeg.exe).Source
rustup run $toolchain cargo test --locked --release --target x86_64-pc-windows-gnu
rustup run $toolchain cargo build --locked --release --target x86_64-pc-windows-gnu
.\target\x86_64-pc-windows-gnu\release\instant-replay.exe
```

Если `ffmpeg.exe` отсутствует в `PATH`, задайте `INSTANT_REPLAY_FFMPEG` полным путём к файлу. Он нужен только при сборке. База данных не требуется.

## Лицензия

Исходный код Instant Replay — [MIT](LICENSE). FFmpeg в репозиторий не входит. При распространении EXE учитывайте [условия лицензии встроенной сборки FFmpeg](https://ffmpeg.org/legal.html).

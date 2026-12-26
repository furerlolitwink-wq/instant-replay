# Instant Replay

## [Скачать для Windows x64 — instant-replay.exe](https://github.com/furerlolitwink-wq/instant-replay/releases/latest/download/instant-replay.exe)

Установка не нужна. На [странице релиза](https://github.com/furerlolitwink-wq/instant-replay/releases/latest) выберите **Assets → instant-replay.exe**. Архивы **Source code** содержат исходники. Для NVIDIA и Intel сначала [настройте кодировщик](#запуск).

**Сначала сыграйте. Потом решите, что сохранить.**

Instant Replay для Windows сохраняет **последние 15–60 секунд игры** по одной горячей клавише. Выиграли раунд в одиночку, заметили редкий баг или хотите разобрать ошибку? Нажмите **Alt+F10** прямо в игре — получите один MP4 с системным звуком. Уведомление подтвердит сохранение, не переключая фокус с игры.

Запустите запись перед матчем и выберите монитор. Приложение хранит недавние кадры во временном буфере и автоматически удаляет старые. В папку `clips` попадают только выбранные моменты — после игры не придётся просматривать многочасовую запись.

## Качество записи

| Режим | Частота кадров | Целевой битрейт буфера | Когда выбрать |
| --- | ---: | ---: | --- |
| Эконом | 30 FPS | 8 Мбит/с | Для разбора ошибок и снижения нагрузки на диск |
| Баланс | 60 FPS | 20 Мбит/с | Для повседневной записи динамичных матчей |
| Высокое | 60 FPS | 35 Мбит/с | Для сцен с быстрыми поворотами камеры и множеством мелких деталей |

## Как запись влияет на игру

Instant Replay захватывает кадры через Windows Desktop Duplication. Во время фоновой записи видео кодирует аппаратный блок видеокарты, освобождая процессор от этой работы. На AMD видеокарта также преобразует цвета кадров перед кодированием.

При сохранении клипа процессор заново кодирует выбранный отрывок в H.264. В этот момент нагрузка может кратковременно вырасти. Влияние на FPS зависит от игры, оборудования и настроек. Если игра уже загружает видеокарту до предела, начните с режима **«Эконом»**.

## Запуск

1. Запустите `instant-replay.exe` из папки с правом записи. FFmpeg уже встроен в собранный EXE.
2. Выберите монитор, длительность и качество, затем запустите запись.
3. Дождитесь заполнения буфера и нажмите **Alt+F10**. Клип появится в `clips` рядом с EXE. Сочетание можно изменить в окне приложения.

По умолчанию используется AMD AMF. Для NVIDIA или Intel сохраните [config.example.toml](https://raw.githubusercontent.com/furerlolitwink-wq/instant-replay/main/config.example.toml) как `config.toml` рядом с EXE и укажите соответственно `h264_nvenc` или `h264_qsv` в `encoder`. Если файл уже существует, измените только этот параметр. Перезапустите приложение.

## Сборка из исходников

Нужны Windows 10/11 x64, видеокарта с аппаратным H.264 и актуальным драйвером, [Rustup](https://rustup.rs/), [MinGW-w64](https://www.mingw-w64.org/) с `gcc` в `PATH` и [статическая сборка FFmpeg для Windows](https://ffmpeg.org/download.html#build-windows) с `ddagrab`, AAC, `libx264` и нужным аппаратным H.264-кодировщиком. Для AMD также нужен фильтр `vpp_amf`.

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

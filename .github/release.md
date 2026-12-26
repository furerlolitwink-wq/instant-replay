## [Скачать Instant Replay для Windows x64 (.exe)](https://github.com/furerlolitwink-wq/instant-replay/releases/download/{tag}/instant-replay.exe)

Или откройте **Assets** внизу страницы и выберите **`instant-replay.exe`**. Архивы **Source code** нужны только для сборки из исходников.

Сохраните последние **15–60 секунд игры** одним нажатием клавиш. Программа записывает выбранный монитор с системным звуком в фоновом режиме. Можно выбрать 30 или 60 кадров/с. Аппаратное кодирование снижает нагрузку на процессор во время записи.

### Как сохранить первый клип

1. Поместите `instant-replay.exe` в отдельную папку с правом записи. Установка не требуется, FFmpeg встроен.
2. Запустите приложение, выберите монитор, длительность и качество. Начните запись перед игрой.
3. Дождитесь заполнения буфера и нажмите **Alt+F10**. Готовый MP4 появится в папке `clips` рядом с программой. Сочетание клавиш можно изменить в окне приложения.

**Требования:** Windows 10/11 x64 и видеокарта с аппаратным кодированием H.264. По умолчанию включён AMD AMF. Для NVIDIA и Intel см. [настройку кодировщика](https://github.com/furerlolitwink-wq/instant-replay/blob/{tag}/README.md#запуск).

Instant Replay — MIT. Встроен FFmpeg 9.1 Essentials ([сборка и настройки](https://www.gyan.dev/ffmpeg/builds/packages/ffmpeg-9.1-essentials_build.zip), [исходный код](https://github.com/FFmpeg/FFmpeg/tree/74e4393595), [GPLv3](https://www.gnu.org/licenses/gpl-3.0.html)).

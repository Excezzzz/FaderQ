# MIDI-контроллеры FaderQ

Zoom R8 проверен на EndeavourOS Linux. Остальные профили экспериментальные. Для них проверена обработка тестовых MIDI-сообщений.

При подключении FaderQ ищет один MIDI-вход по имени порта в порядке таблицы. Если одной модели соответствуют несколько входов, автоматическое подключение останавливается. Без MIDI микшер остаётся доступен с экрана.

| Контроллер | Назначения | Проверка |
| --- | --- | --- |
| Zoom R8 | 8 фейдеров, Master, колесо, кнопки каналов и транспорта | Запись ALSA и частичная проверка панели |
| Zoom R16 / R24 | 8 фейдеров, Master и транспорт в режиме Mackie Control | По руководствам [R16](https://zoomcorp.com/media/documents/E_R16_AIF_.pdf#page=8) и [R24](https://www.zoom.co.jp/sites/default/files/products/downloads/pdfs/R24_audioInterfaceManual_english.pdf#page=32) |
| Korg nanoKONTROL2 | 8 фейдеров без Master, 8 панорам, Mute и транспорт | [Режим CC](https://cdn.korg.com/us/support/download/files/902f10b95c3bac3b52113b0d8799a9e7.pdf), [раскладка](https://interactiondesign.zhdk.ch/site/assets/files/6787/thesis_waviic_dt_ssj.pdf#page=25) |
| AKAI MIDImix | 8 фейдеров, Master, нижний ряд панорам и Mute | [Сторонняя раскладка](https://github.com/frank890417/open-audiovisual/blob/main/packages/midi/profiles/akai-midimix.json) |
| Behringer X-Touch | MC, USB, 8 фейдеров и Master, панорама, Mute, транспорт | Экспериментальный, [режимы X-Touch](https://behringer.com/en/products/0808-AAD) |
| Behringer X-Touch Mini | Standard, Preset A, 8 энкодеров громкости, Master и Mute | Экспериментальный, [карта MIDI, стр. 24](https://m.media-amazon.com/images/I/A1EM83K88jL.pdf#page=24) |
| Behringer BCF2000 | MC C (Cubase), 8 фейдеров без Master, панорама, Mute, транспорт | Экспериментальный, [таблица эмуляции, стр. 4](https://mountainutilities.eu/sites/default/files/user/b-control/Some%20manuals%20and%20info/bcf2000_emulation_modes.pdf#page=4) |
| Novation Launch Control XL | Factory 1, 8 фейдеров без Master, панорама и Mute | Экспериментальный, [шаблоны MK1 и MK2](https://support.novationmusic.com/hc/en-gb/articles/4411807214226-Launch-Control-XL-MK-1-and-2-Components-guide), [карта Ardour](https://github.com/Ardour/ardour/blob/master/share/midi_maps/Novation_LaunchControl_XL.map) |
| PreSonus FaderPort v2 | Studio One, один канал без Master, панорама, Mute, транспорт | Экспериментальный, [протокол FP2, § 8.2](https://shop.scavino.it/files/scavino_Files/DocFiles/000/018/329/Manuale-PreSonus-FaderPort-V2.pdf#page=45) |
| Mackie Control Universal | Mackie Control, 8 фейдеров и Master, панорама, Mute, транспорт | Экспериментальный, [режимы и порты MCU Pro](https://mackie.com/img/file_resources/MCU_Pro-XT_Pro_OM.pdf#page=4) |

## Режимы и ограничения экспериментальных профилей

Режим и шаблон выбирают на самом пульте. FaderQ узнаёт вход по имени, но не проверяет его режим. Используйте основной порт устройства. Вход внешнего MIDI-интерфейса с произвольным именем автоматически не распознаётся. Профили описывают только входящие сообщения. Управления моторами, подсветкой, дисплеями и переключения банков нет.

Номера MIDI-каналов ниже начинаются с 1. Номера CC и нот записаны в десятичной системе. Назначения в FaderQ могут отличаться от подписей на корпусе или назначения в DAW.

- **X-Touch, BCF2000 и Mackie Control Universal.** В основе профилей лежит [стороннее описание протокола MCU](https://github.com/NicoG60/TouchMCU/blob/main/doc/mackie_control_protocol.md). Фейдеры передают Pitch Bend на каналах 1–8, отдельный Master на канале 9. У BCF2000 отдельного Master в профиле нет. На канале 1 энкодеры передают CC 16–23, Mute — ноты 16–23, транспорт REW, FF, STOP, PLAY, REC — ноты 91–95. Для MCU Pro нужен порт 1. HUI, Logic Control, X-Touch Compact и расширители XT не входят в эти профили.
- **X-Touch Mini.** Для заводского слоя A нужен MIDI-канал 11. CC 1–8 управляют громкостью в абсолютном режиме, фейдер CC 9 — Master. Верхний ряд кнопок (ноты 8–15) назначен на Mute. Слой B, режим MC, панорама и транспорт не назначены.
- **Launch Control XL.** Профиль рассчитан на [Factory 1](https://openaudiovisual.com/controllers/novation-launch-control-xl-mk2/) исходного XL и MK2, MIDI-канал 9. Фейдеры передают CC 77–84, нижний ряд регуляторов — CC 49–56. Нижний ряд кнопок Track Control (ноты 73–76 и 89–92) управляет Mute. Пользовательские шаблоны и XL 3 не проверялись.
- **FaderPort v2 (2018).** В режиме Studio One на входе PreSonus FP2 фейдер передаёт Pitch Bend на канале 1, Mute — ноту 16, транспорт — ноты 91–95. FaderQ назначает Session Navigator (CC 60) на панораму первого канала. Выбора дорожки нет. [FaderPort Classic](https://support.presonus.com/hc/en-us/articles/360005060871-FaderPort-Classic-Packet-Messaging) использует другой протокол. Модели 8 и 16 в профиль не входят.

Для абсолютных регуляторов панорамы предусмотрен подхват текущего положения. Для относительных энкодеров поле `Layout.relative` отмечает шаги. В MCU значения 1 и 65 означают противоположные направления. Для FP2 направление и величина шага на оборудовании не проверены. Транспорт не запускает запись.

В `fixtures/*.hex` находятся синтетические сообщения по три байта на строку. Тесты сверяют их с порядком регуляторов в профиле, проверяют оба направления относительного энкодера и пары нажатий и отпусканий.

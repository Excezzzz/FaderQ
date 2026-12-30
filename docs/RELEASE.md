# Подготовка выпуска FaderQ

Workflow [Linux and Windows](../.github/workflows/linux.yml) проверяет Ubuntu 24.04, Arch Linux и две сборки Windows x86_64 с проверкой установщика. Push в ветку, pull request и ручной запуск с пустым полем `publish` только проверяют сборки и сохраняют артефакты Actions.

**Отправка нового аннотированного тега `v0.1.0-alpha.15` запускает публикацию.** Отправляйте тег только после явного разрешения владельца на эту версию. Альтернативный способ публикации через Run workflow описан ниже. Используйте один способ для каждого выпуска.

## Версия и файлы

Проверьте версию пакета `faderq` в Cargo.toml и Cargo.lock. Скрипты сборки используют `--locked`. В packaging/PKGBUILD значение `pkgver` должно совпадать с версией Cargo после замены дефиса на точку. Для нового выпуска используйте `pkgrel=1`. Скрипт проверяет версию, исходный PKGBUILD остаётся без изменений.

Исходники для каждой сборки упаковывает `scripts/package-source.sh` из Git HEAD. При публикации прикладывайте архив исходников вместе с исполняемыми файлами. Лицензия проекта — AGPL-3.0-only.

| Пример для 0.1.0-alpha.15 | Файл в `target/dist` | RNNoise |
|---|---|---|
| Исходники | `FaderQ-0.1.0-alpha.15-source.tar.gz` | Скрипт сборки |
| Arch / EndeavourOS | `faderq-0.1.0.alpha.15-1-x86_64.pkg.tar.zst` | системная |
| Ubuntu 24.04 | `faderq_0.1.0-alpha.15_amd64.deb` | встроена в DSP |
| Архив из Ubuntu | `FaderQ-0.1.0-alpha.15-linux-x86_64.tar.gz` | встроена в DSP |
| Windows ZIP | `FaderQ-0.1.0-alpha.15-windows-x86_64.zip` | не используется |
| Windows Setup | `FaderQ-0.1.0-alpha.15-windows-x86_64-setup.exe` | не используется |

Для каждого файла создаётся соседний `.sha256`. Внутри deb версия имеет вид `0.1.0~alpha.15`, чтобы предварительная версия сортировалась раньше стабильной. В имени файла сохранён дефис Cargo, чтобы [GitHub не переименовал вложение](https://docs.github.com/en/rest/releases/assets#upload-a-release-asset) и проверка SHA-256 работала после загрузки.

## Проверки перед выпуском

Работайте из корня проекта в чистых одноразовых средах без доступа к устройствам, домашнему каталогу и сокетам рабочего сеанса. Для упаковки Linux нужны Bash, Rust с Cargo, компилятор C, pkg-config, binutils, Python 3.11+ с tomllib и desktop-file-utils. Для каждой платформы используйте отдельное дерево сборки. Нужны Cargo.lock, build.rs, исходники, tests, fixtures, docs, scripts и packaging.

- На Ubuntu workflow выполняет `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings` и `cargo test --locked`. После сборки сверяет бинарник и README из deb и архива. В чистом контейнере Ubuntu проверяет установку deb без рекомендованных пакетов, разрешение библиотек, наличие filter-chain, playerctl, лицензий, значка и пункта меню, затем удаление.
- В контейнере Arch непривилегированный пользователь запускает тесты Cargo, MPRIS на отдельной шине D-Bus и тесты с частными сокетами PipeWire. Используются синтетические данные и профиль WirePlumber `policy`. Затем makepkg проверяет зависимости. `test-package-arch.sh` проверяет установку и удаление в отдельном корне pacman через fakeroot, сравнивает бинарник и проверяет desktop-файл. Этот тест пропускает разрешение зависимостей.
- В отчёте о выпуске отделяйте результаты CI от [измерений на оборудовании](HARDWARE.md). CI не проверяет задержку реальной карты, физические фейдеры, смену USB-устройств, графический сеанс, автозапуск или восстановление маршрутов после сбоя.

## Arch Linux x86_64

В одноразовом контейнере `archlinux:base-devel` подготовьте пакеты и идентификатор D-Bus для тестов.

```bash
pacman -Syu --noconfirm --needed base-devel git rust python desktop-file-utils \
  rnnoise playerctl alsa-lib libpipewire pipewire pipewire-audio pipewire-pulse libpulse \
  wireplumber libxkbcommon libxkbcommon-x11 libglvnd wayland libx11 libxcb libxcursor libxi \
  dbus systemd python-gobject
dbus-uuidgen --ensure
```

Далее работайте обычным пользователем с правом записи в каталог проекта. Системная RNNoise требуется в версии `1:0.2` или новее. Для библиотек X11, которые winit открывает во время работы, скрипт дополняет временную копию PKGBUILD зависимостями `libxcursor`, `libxi` и `libxkbcommon-x11`.

```bash
unset MSD_RNNOISE_PREFIX C_INCLUDE_PATH LIBRARY_PATH
export XDG_RUNTIME_DIR=$(mktemp -d)
cargo test --locked
scripts/test-transport.sh
scripts/test-audio.sh
scripts/test-signal.sh
scripts/package-native.sh arch
pkg=$(awk -F= '/^pkgver=/{v=$2} /^pkgrel=/{r=$2} END{print "faderq-" v "-" r "-x86_64.pkg.tar.zst"}' packaging/PKGBUILD)
scripts/test-package-arch.sh "target/dist/$pkg"
scripts/test-install-user.sh
(cd target/dist && sha256sum --check "$pkg.sha256")
```

## Ubuntu 24.04 amd64

В чистой Ubuntu со стабильным Rust, rustfmt и Clippy выполните в одной сессии Bash следующие команды. В контейнере от root префикс `sudo` можно опустить.

```bash
sudo apt-get update
sudo apt-get install -y --no-install-recommends build-essential pkg-config autoconf automake \
  libtool curl ca-certificates libasound2-dev libpulse-dev libpipewire-0.3-dev \
  libspa-0.2-dev desktop-file-utils dpkg python3
scripts/prepare-rnnoise.sh
export MSD_RNNOISE_PREFIX="$PWD/target/rnnoise-0.2-static"
export C_INCLUDE_PATH="$MSD_RNNOISE_PREFIX/include"
export LIBRARY_PATH="$MSD_RNNOISE_PREFIX/lib"
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
scripts/package-native.sh deb
scripts/package-source.sh
scripts/package-linux.sh
```

[Подготовка RNNoise](../scripts/prepare-rnnoise.sh) загружает исходники Xiph v0.2 и модель `0b50c45`, проверяет SHA-512 и собирает статическую библиотеку с `-fPIC`. Для сборки без загрузки этих архивов заранее поместите их в `target/rn.tar.gz` и `target/rn-model.tar.gz`. Actions кэширует оба файла по содержимому скрипта. Проверка сумм обязательна и для файлов из кэша. При несовпадении замените повреждённый архив.

`MSD_RNNOISE_PREFIX` задаёт абсолютный путь к подготовленной библиотеке. `C_INCLUDE_PATH` и `LIBRARY_PATH` нужны автономному C-тесту. Упаковка находит модуль DSP по отчёту текущей сборки Cargo и проверяет через readelf, что статическая сборка обходится без `librnnoise.so`, а системная использует её.

Архив включает исполняемый файл и [краткую инструкцию](QUICKSTART.md). Для работы по-прежнему нужны совместимые glibc, ALSA, libpulse, PipeWire с filter-chain и pipewire-pulse, WirePlumber, графические библиотеки X11/Wayland и OpenGL/EGL. Для управления плеером нужны playerctl и timeout из coreutils. Вызов `scripts/package-linux.sh` без `MSD_RNNOISE_PREFIX` создаёт архив с системной RNNoise под тем же именем. Для GitHub берите архив из задания Ubuntu.

## Windows x86_64

На `windows-latest` задание `windows-msvc` запускает тесты и собирает release с нативным MSVC. Обе команды обязательны для публикации. Для повторения в PowerShell нужны rustup и инструменты Visual Studio для C++ с Windows SDK.

```powershell
$env:RUSTUP_TOOLCHAIN = "stable-x86_64-pc-windows-msvc"
rustup toolchain install stable-x86_64-pc-windows-msvc --profile minimal --no-self-update
cargo test --locked
cargo build --release --locked
```

ZIP и установщик NSIS для пользователей создаёт отдельное задание `windows`. Оно собирает нативный GUI через MinGW на Ubuntu 24.04. Для воспроизведения нужны Bash, Python 3.11+, стабильный Rust с rustup и следующие инструменты.

```bash
sudo apt-get update
sudo apt-get install -y --no-install-recommends gcc-mingw-w64-x86-64-win32 binutils-mingw-w64-x86-64 python3 nsis
rustup target add x86_64-pc-windows-gnu
scripts/package-windows.sh
(cd target/dist && sha256sum --check *-windows-x86_64.zip.sha256 *-windows-x86_64-setup.exe.sha256)
```

Если компилятор распакован локально в `target/wintools`, перед сборкой загрузите подготовленное окружение командой `source target/winenv` из корня проекта. В CI компилятор доступен через системный PATH.

Скрипт проверяет формат PE x86_64, подсистему GUI, импорты библиотек MinGW и совпадение файлов в ZIP с подготовленными оригиналами. CI дополнительно проверяет состав архива и уведомления. Нативные тесты MSVC не запускают GUI из ZIP. Перед выпуском отдельно проверьте запуск, повторный запуск и выход из трея на Windows. Архив содержит неподписанный `FaderQ.exe`, [инструкцию](WINDOWS.md) под именем `README.md`, `LICENSE` и `THIRD-PARTY-NOTICES.txt`.

### Установка, обновление и удаление в Windows

Установщик `FaderQ-0.1.0-alpha.15-windows-x86_64-setup.exe` использует те же четыре файла, что и ZIP. Оба варианта без цифровой подписи. Запускайте установщик от обычного пользователя. Программа устанавливается в `%LOCALAPPDATA%\Programs\FaderQ`. Ярлык появляется в Start, запись удаления — в **Settings → Apps → Installed apps → FaderQ**.

Перед обновлением или удалением выберите **Quit** в меню значка FaderQ в трее. Для обновления запустите новый установщик поверх старой версии. Установщик сначала распаковывает файлы во временный каталог, затем заменяет файлы приложения с резервными копиями на время замены. При первой установке конфликт имён с существующими файлами или ярлыком останавливает установку.

Удаление по умолчанию сохраняет настройки. Ответ **Yes** на отдельный вопрос об удалении настроек удаляет только `sound.db`, `sound.db-wal`, `sound.db-shm` и `sound.db-journal` в `%LOCALAPPDATA%\FaderQ`. Эту базу использует и переносная версия. Другие файлы сохраняются. Ключ `/S` включает тихий режим установки или удаления с сохранением настроек.

Задание `windows-setup` на чистой Windows проверяет тихую установку, повторную установку, совпадение файлов с ZIP, ярлык, запись удаления и сохранность тестовых настроек и постороннего файла после удаления. Оно не запускает микшер. Отдельно проверьте интерактивный отказ при работающем приложении и удаление тестовой базы по явному подтверждению в одноразовой учётной записи.

## Вложенные ресурсы и лицензии

Скрипты упаковки берут тексты лицензий Hack Regular, Noto Emoji Regular, Ubuntu Light и Emoji Icon Font из той версии `epaint_default_fonts`, которую собрал Cargo. В уведомления также входят перечень использованных пакетов Cargo, включая инструменты сборки, их декларации лицензий и доступные в корне пакетов файлы лицензий и уведомлений. Системный Noto Sans устанавливается отдельно по желанию.

- Arch включает `/usr/share/licenses/faderq/THIRD-PARTY-NOTICES.txt`. Системную RNNoise и её лицензию предоставляет пакет rnnoise.
- Ubuntu включает все уведомления и полный текст COPYING RNNoise 0.2 (BSD-3-Clause) в `/usr/share/doc/faderq/copyright`. Этот файл сохраняется и в минимальных образах с исключённой документацией.
- В tar.gz лежат `THIRD-PARTY-NOTICES.txt` и, при статической сборке, `COPYING.rnnoise`.

Перед публикацией проверьте права на распространение, включая модель RNNoise и зависимости без собственного файла лицензии в архиве Cargo. Автоматический сбор уведомлений не заменяет эту проверку. Лицензию самого проекта выбирает владелец. Исключите из вложений личные настройки, логи и аудиозаписи.

## Проверка выпуска в Actions

1. Включите в коммит изменения версий и английский текст [docs/NOTES.md](NOTES.md). Для проверки выберите **Actions → Linux and Windows → Run workflow** на основной ветке и оставьте `publish` пустым.
2. Проверьте результаты `ubuntu`, `arch`, `windows`, `windows-msvc` и `windows-setup`. Скачайте `linux-ubuntu-amd64`, `linux-arch-x86_64` и `windows-x86_64`. Распакуйте содержимое трёх артефактов в один пустой каталог. Сверьте шесть имён по таблице и выполните `sha256sum --check *.sha256`.
3. Сверьте SHA проверенного коммита с выбранной ревизией. Ограничьте право создавать, переносить и удалять теги `v*` через правила репозитория. Аннотация сама по себе не подтверждает полномочия автора.

## Публикация по тегу

После разрешения владельца выполните команды для проверенного коммита в чистом дереве. Отправляйте только нужный тег.

```bash
git rev-parse HEAD
git tag -a v0.1.0-alpha.15 -m "FaderQ v0.1.0-alpha.15" HEAD
git push origin refs/tags/v0.1.0-alpha.15
```

Workflow сверяет имя тега с `v<версия Cargo>`, проверяет тип объекта, имя внутри аннотации, целевой коммит и наличие текста в `docs/NOTES.md`. Стабильная версия, лёгкий тег, обновление существующего тега или несовпадение версии блокируют публикацию. Перед выпуском workflow повторно сверяет SHA объекта тега и вызывает [gh release create](https://cli.github.com/manual/gh_release_create) с `--verify-tag` и `--notes-file`. Текст берётся из проверенного коммита.

## Ручная публикация без готового тега

После отдельного разрешения владельца выберите **Run workflow** на основной ветке и введите точно `publish v0.1.0-alpha.15`. Убедитесь, что ветка по-прежнему указывает на проверенный коммит. Другая ветка, неверная команда, стабильная версия или существующий тег блокируют этот способ. GitHub создаёт тег на SHA запуска и автоматически составляет заметки.

## Контроль публикации и восстановление

Оба способа заново запускают пять заданий. Только после их успеха задание `prerelease` получает `contents: write`. Оно скачивает артефакты текущего запуска в отдельный каталог, сверяет точные имена и SHA-256 и прикладывает шесть файлов и шесть сумм к предварительному выпуску без отметки Latest. Проверьте вложения и текст на странице выпуска.

**Re-run jobs** не публикует выпуск. При сбое проверьте журнал, тег, черновик и уже загруженные вложения. Не переносите тег и не запускайте ручное создание поверх существующего тега. Согласуйте с владельцем дальнейшие действия и новую попытку публикации.

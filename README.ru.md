# FreePhoenix

[English version](README.md)

Нативный неофициальный клиент Discord с открытым кодом, написанный на Rust. Без
Electron и веб-интерфейса: окно рисует видеокарта через
[GPUI](https://github.com/zed-industries/gpui).

**Проект не связан с Discord (Not affiliated with Discord).** Discord является
товарным знаком его владельца.

## Статус

Ранняя разработка. Можно войти по токену бота, читать текстовые каналы его
серверов вместе с историей, отправлять сообщения и сразу видеть новые. Разметка,
ответы, правка, удаление, картинки, файлы, embeds, реакции и эмодзи проверяются;
ветки, форумы и остальное появятся позже. Голос и личные сообщения пока не работают.

- [План работ](docs/ROADMAP.md)
- [Сравнение функций с Discord](docs/PARITY.md)
- [Замеры](docs/PERFORMANCE.md)

## Риск для аккаунта

FreePhoenix входит по токену бота, это Discord разрешает.

Вход с личным аккаунтом запланирован отдельным режимом, по умолчанию он будет
выключен. **Сторонние клиенты нарушают правила Discord, и аккаунт могут
заблокировать.** FreePhoenix не выдаёт себя за официальный клиент и не обходит
капчу, антиспам и ограничения Nitro.

## Первый запуск

Нужен свой бот:

1. Создайте приложение в
   [Discord Developer Portal](https://discord.com/developers/applications).
2. На странице **Bot** включите **Message Content Intent**. Без него Discord
   скрывает тексты чужих сообщений.
3. На странице **Installation** добавьте scope `bot` и права View Channels, Send
   Messages и Read Message History. Затем откройте ссылку с этой страницы и
   добавьте бота на сервер, которым вы управляете.
4. Скопируйте токен со страницы **Bot** и вставьте его в FreePhoenix. Никому его
   не показывайте: он даёт полный контроль над ботом. Если токен утёк, сбросьте
   его на той же странице.

## Установка

В каждом релизе будет четыре файла и `SHA256SUMS`. До первого релиза такие же
файлы прикладываются к каждому pull request как artifacts. Чтобы их скачать,
нужно войти в GitHub.

Проверить файл можно командой `sha256sum --check --ignore-missing SHA256SUMS`,
в Windows командой `Get-FileHash <файл>`.

### Windows 10 и 11, установщик

Запустите `FreePhoenix-<версия>-windows-x64-setup.exe`. Программа ставится для
текущего пользователя, права администратора не нужны. Для обновления запустите
установщик новой версии. Удаление: «Параметры» → «Приложения».

### Windows 10 и 11, portable

Распакуйте `FreePhoenix-<версия>-windows-x64-portable.zip` и запустите
`freephoenix.exe`. Настройки, кэш и логи лежат в папке `data` рядом. Этот режим
включает пустой файл `portable`, не удаляйте его.

### Предупреждение SmartScreen

Файлы для Windows не подписаны: сертификат стоит денег. Поэтому SmartScreen
предупредит о неизвестном издателе. Не отключайте SmartScreen. Сначала сверьте
файл с `SHA256SUMS`, а если не хотите доверять готовому файлу, соберите
программу из исходников.

### Arch Linux

```sh
sudo pacman -U freephoenix-<версия>-1-x86_64.pkg.tar.zst
```

Удаление: `sudo pacman -R freephoenix`. В AUR пакета нет.

### Другие дистрибутивы Linux, AppImage

```sh
chmod +x FreePhoenix-<версия>-x86_64.AppImage
./FreePhoenix-<версия>-x86_64.AppImage
```

Нужны glibc 2.35 или новее и драйвер видеокарты с Vulkan или OpenGL из вашей
системы. Данные лежат в папке `FreePhoenix-data` рядом с файлом. Если FUSE
недоступен, добавьте `--appimage-extract-and-run`.

## Где хранятся данные

**Токен** хранится только в системном хранилище: Secret Service в Linux и
Credential Manager в Windows. В Linux для этого должно работать хранилище
паролей, например KWallet или GNOME Keyring, иначе входить придётся при каждом
запуске. Это верно и для portable-версий. Из папки `data` токен мог бы утечь
вместе с её копией, поэтому после переноса portable-версии на другой компьютер
нужно войти заново.

**Серверы, последние сообщения**, до 100 на канал, **и картинки**, до 256 МБ,
лежат в кэше без шифрования, чтобы окно не было пустым во время подключения, а
картинки не скачивались заново. При выходе из
аккаунта удаляются и токен, и этот кэш.

## Сборка из исходников

Нужен актуальный стабильный Rust.

| Система | Что ещё нужно |
| --- | --- |
| Arch | `base-devel fontconfig libxcb libxkbcommon libxkbcommon-x11 wayland vulkan-icd-loader` |
| Ubuntu 22.04+ | `build-essential pkg-config libfontconfig-dev libxcb1-dev libxkbcommon-dev libxkbcommon-x11-dev` |
| Windows | Visual Studio Build Tools с компонентами C++ и Windows SDK |

```sh
cargo run --release
```

Сборка пакетов описана в [docs/PACKAGING.md](docs/PACKAGING.md) (на английском).

## Лицензия

На ваш выбор: [Apache License 2.0](LICENSE-APACHE) или [MIT](LICENSE-MIT).
Лицензии библиотек: [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt).

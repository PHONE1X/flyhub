// Every user-facing string, in both languages.
//
// Two rules kept this simple enough to do in one pass:
//   * keys are dotted paths describing the *meaning*, not the English word, so a
//     translation never has to be re-derived from a renamed label;
//   * nothing is translated that a user does not read — device paths, protocol
//     names and the vendor's own wording stay as they are.
//
// The language is stored next to the other settings and read at startup, so the
// window opens in the right one without a flash of English.

export type Lang = "ru" | "en";

export const strings = {
  en: {
    "app.tagline": "Vader 5 Pro · CD2",
    "nav.pad": "Controller",
    "nav.motion": "Gyroscope",
    "nav.buttons": "Buttons",
    "nav.profiles": "Profiles",
    "nav.light": "Pad light",
    "nav.dock": "Dock",
    "nav.triggers": "Triggers",
    "nav.lab": "Rumble lab",
    "nav.about": "About",
    "common.connected": "connected",
    "common.notFound": "not found",
    "common.refresh": "Refresh",
    "common.apply": "Apply",
    "common.save": "Save",
    "common.cancel": "Cancel",
    "common.none": "nothing",
    "common.enabled": "on",
    "common.disabled": "off",
    "common.language": "Language",
    "common.lastError": "Last error",

    "pad.title": "Controller",
    "pad.sub": "Flydigi Vader 5 Pro — identity, mode and a rumble check",
    "pad.firmware": "Firmware",
    "pad.battery": "Battery",
    "pad.triggers": "Triggers",
    "pad.charging": "charging",
    "pad.inputMode": "Input mode",
    "pad.inputModeHint":
      "The controller has to stay in XInput mode, otherwise Steam or reWASD takes the buttons first and the system sees nothing. FlyHub asserts the mode when the controller connects; press the button if something else took it over.",
    "pad.keepXinput": "Keep in XInput mode",
    "pad.testRumble": "Test rumble",
    "pad.motors": "What the four motors are",
    "pad.motorsHint":
      "Two motors sit in the grips — the heavy one on the left, the light one on the right, and those are the only two a game can address through XInput. Two more sit in the triggers and are normally silent. The Triggers page makes them follow the grips, shaped by how far the trigger is pulled.",
    "pad.motorsCount": "2 motors",
    "pad.keptXinput": "Controller kept in XInput mode",
    "pad.rumbleSent": "Sent a rumble frame to all four motors",
    "pad.awakeSet": "The pad will not sleep now",
    "pad.sleep": "Sleep",
    "pad.sleepHint":
      "A sleeping pad leaves the USB bus entirely: nothing can talk to it, not even to wake it. A button press is the only way back.",
    "pad.keepAwake": "Keep the pad awake",
    "pad.sleepAfter": "Sleep after 30 min",

    "trig.title": "Adaptive triggers",
    "trig.sub": "The trigger motors follow the grips, shaped by how far the trigger is pulled",
    "trig.running": "engine running",
    "trig.stopped": "engine stopped",
    "trig.honest": "What this is, honestly",
    "trig.honestHint":
      "These are rumble motors, not force triggers: nothing pushes back on your finger the way a DualSense does. What they can do is carry the grips' vibration into the triggers, get stronger the deeper you pull, click like a mechanism a little past halfway, and punch on an impact — which is most of what makes a trigger feel alive.",
    "trig.enabled": "Trigger rumble",
    "trig.enabledHint": "Off: the triggers stay silent and only the grips rumble.",
    "trig.gain": "Strength",
    "trig.touch": "Wake at a light touch",
    "trig.full": "Full strength at depth",
    "trig.idle": "Released trigger (the rattle)",
    "trig.cross": "Bleed from the other grip",
    "trig.floor": "Ignore vibration below",
    "trig.click": "Detent click",
    "trig.clickHint":
      "A short hard buzz when the trigger passes the depth below — the feel of a mechanism catching. Only fires while a game is vibrating, so menus are quiet.",
    "trig.clickAt": "Click at depth",
    "trig.clickLevel": "Click strength",
    "trig.accent": "Impact punch",
    "trig.accentHint":
      "A sudden rise in the game's vibration punches both triggers to full for a moment — the feel of a shot or a hit.",
    "trig.testFull": "Test: full",
    "trig.testLight": "Test: light",
    "trig.preset": "Default",
    "trig.presetShooter": "Shooter",
    "trig.presetRacing": "Racing",
    "trig.presetQuiet": "Quiet",
    "trig.engine": "Engine",
    "trig.engineLinux":
      "On Linux the levels come from a probe on the kernel's controller driver, so nothing sits between the game and the pad. It runs in a small root service; the interface only sends it settings.",
    "trig.engineWindows":
      "On Windows the levels come from a virtual Xbox 360 pad: the game talks to it, this app hears the rumble and forwards it to the real controller.",
    "trig.frames": "Frames out",
    "trig.events": "Game events",
    "trig.source": "Source",
    "trig.saved": "Trigger settings applied",

    "prof.title": "Profiles",
    "prof.sub": "The pad's own remapping — written into the controller, not into this app",
    "prof.active": "active",
    "prof.why": "Why this is the good kind of remapping",
    "prof.whyHint":
      "A binding written here lives in the pad's flash. It applies with no software running, on any OS, and survives a replug — and it is the only way to remap M1–M4, C, Z, LM, RM and O, because those buttons never reach the system as their own events.",
    "prof.slots": "Slots",
    "prof.makeActive": "Make this slot active",
    "prof.remap": "Button remapping",
    "prof.remapHint":
      "The nine buttons below only exist on the pad. Everything else reaches the system directly and is remapped by games or by the app.",
    "prof.write": "Write to the pad",
    "prof.discard": "Discard, re-read",
    "prof.written": "Profile written to the pad",

    "light.title": "Pad light",
    "light.sub": "The ring on the controller, including the low-charge blink",
    "light.off": "completely off",
    "light.lit": "lit",
    "light.turnOff": "Turn the light off",
    "light.turnOffHint":
      "One black frame at zero brightness. The pad plays stored frames rather than generating light, so this is the frame that has nothing to show — and with the LED controller given nothing, the red blink at low charge has nothing to blink on either.",
    "light.readCurrent": "Read current",
    "light.now": "What the ring is doing now",
    "light.brightness": "Brightness",
    "light.mode": "Mode",
    "light.leds": "LEDs",
    "light.colour": "Colour and brightness",
    "light.solid": "Solid",
    "light.rainbow": "Rainbow",
    "light.blinkNote": "A note on the blink",
    "light.blinkHint":
      "The blink is drawn by the pad's own LED controller on a low battery, and no command in the vendor SDK, the vendor app or the register space the community has mapped turns it off. Two honest options: light off completely, which silences it, or keep the light on and accept the blink.",

    "dock.title": "Charging dock",
    "dock.sub": "Flydigi CD2 — 162 LEDs, four switches, charge state",
    "dock.firmware": "Firmware",
    "dock.padOnDock": "Pad on dock",
    "dock.lightingNow": "Lighting now",
    "dock.switches": "Switches",
    "dock.powerDisplay": "Power display",
    "dock.powerDisplayHint": "Play the charge animation while the controller sits on the dock.",
    "dock.ledSync": "Lighting sync",
    "dock.ledSyncHint": "Keep the dock's colour in step with the controller's.",
    "dock.sleepCharging": "Sleep while charging",
    "dock.sleepChargingHint":
      "The vendor calls this \"Intelligent start\". What it really does is turn the lighting off on both devices for as long as a controller is docked.",
    "dock.closeWithSystem": "Close with the system",
    "dock.closeWithSystemHint": "Turn the dock's light off when the computer shuts down.",
    "dock.lighting": "Lighting",
    "dock.lightingHint":
      "The dock plays frames rather than generating them, so every effect is built here and uploaded — a few hundred packets, a couple of seconds.",
    "dock.brightness": "Brightness",
    "dock.period": "Frame interval",
    "dock.colours": "Colours",
    "dock.coloursHint": "A second colour is used by the wave and diagonal effects.",
    "dock.sparkFix": "Fix green sparks",
    "dock.sparkFixHint":
      "Every non-zero channel is kept at 32 or above. Below that the three dies of each LED are not equally visible and green lights first, so a fading animation shows moving green specks instead of a smooth fade.",
    "dock.applyLighting": "Apply lighting",
    "dock.cat": "Cat animation",
    "dock.clock": "Clock",
    "dock.lightOff": "Light off",

    "btn.title": "Buttons",
    "btn.sub": "Any pad button to any key, media key, mouse click or macro",
    "btn.remapping": "Remapping",
    "btn.remappingHint": "Off leaves the pad exactly as it was: every button still reaches the game through XInput.",
    "btn.newBinding": "New binding",
    "btn.padButton": "Button on the pad",
    "btn.does": "Does",
    "btn.key": "Key",
    "btn.keys": "Keys",
    "btn.mediaKey": "Media key",
    "btn.mouseAction": "Mouse action",
    "btn.onlyWhileHolding": "Only while holding",
    "btn.layerHint": "An optional layer button: the binding fires only while it is held.",
    "btn.add": "Add binding",
    "btn.bindings": "Bindings",
    "btn.nothingBound": "Nothing bound yet.",
    "btn.remove": "Remove",
    "btn.howReads": "How it reads the pad",
    "btn.howReadsHint":
      "Input is read from the same node a game reads, so the pad is never switched into a mode of its own. The output is a real keyboard and mouse as far as the system is concerned, which is why a game sees it and no window needs to be focused.",

    "motion.title": "Gyroscope",
    "motion.sub": "Why this one is not shipped, and what it would take",
    "motion.unavailable": "not available on this firmware",
    "motion.short": "The short version",
    "motion.shortHint":
      "The gyroscope works — it was read off this pad. What does not work is getting at it without breaking the controller.",
    "motion.why": "Why",
    "motion.whyHint":
      "The motion sensor and the pad's extra buttons live on a second channel that needs the pad put into its raw-data mode. On a Vader 5 Pro, that mode stops it being a controller: with it on, the pad sends motion and an all-zero button word while the XInput node delivers nothing at all, and Steam loses the pad until it is unplugged.",

    "lab.title": "Rumble lab",
    "lab.sub": "Check each of the four motors on its own",
    "lab.oneAtATime": "One motor at a time",
    "lab.hint": "Useful when a trigger feels dead: this tells you whether the motor is silent or the setting is.",
    "lab.leftGrip": "Left grip",
    "lab.rightGrip": "Right grip",
    "lab.leftTrigger": "Left trigger",
    "lab.rightTrigger": "Right trigger",
    "lab.sendAll": "Send all four",
    "lab.only": "Only",

    "about.title": "About",
    "about.sub": "FlyHub 0.1.0 — open source, MIT",
    "about.what": "What it does",
    "about.devices": "Devices seen on this machine",
    "about.nothingAttached": "Nothing from Flydigi is attached right now.",
    "about.notAffiliated": "Not affiliated",
  },

  ru: {
    "app.tagline": "Vader 5 Pro · CD2",
    "nav.pad": "Контроллер",
    "nav.motion": "Гироскоп",
    "nav.buttons": "Кнопки",
    "nav.profiles": "Профили",
    "nav.light": "Подсветка",
    "nav.dock": "Док-станция",
    "nav.triggers": "Курки",
    "nav.lab": "Моторы",
    "nav.about": "О программе",
    "common.connected": "подключён",
    "common.notFound": "не найден",
    "common.refresh": "Обновить",
    "common.apply": "Применить",
    "common.save": "Сохранить",
    "common.cancel": "Отмена",
    "common.none": "ничего",
    "common.enabled": "вкл",
    "common.disabled": "выкл",
    "common.language": "Язык",
    "common.lastError": "Последняя ошибка",

    "pad.title": "Контроллер",
    "pad.sub": "Flydigi Vader 5 Pro — данные, режим и проверка вибрации",
    "pad.firmware": "Прошивка",
    "pad.battery": "Заряд",
    "pad.triggers": "Курки",
    "pad.charging": "заряжается",
    "pad.inputMode": "Режим ввода",
    "pad.inputModeHint":
      "Контроллер должен оставаться в режиме XInput, иначе Steam или reWASD забирают кнопки первыми и система ничего не видит. FlyHub включает этот режим при подключении; нажми кнопку, если его перехватило что-то другое.",
    "pad.keepXinput": "Вернуть режим XInput",
    "pad.testRumble": "Проверить вибрацию",
    "pad.motors": "Что такое четыре мотора",
    "pad.motorsHint":
      "Два мотора стоят в рукоятях — тяжёлый слева, лёгкий справа, и только их игра может адресовать через XInput. Ещё два стоят в курках и обычно молчат. Страница «Курки» заставляет их повторять рукояти, с силой по глубине нажатия.",
    "pad.motorsCount": "2 мотора",
    "pad.keptXinput": "Режим XInput включён",
    "pad.rumbleSent": "Кадр вибрации отправлен во все четыре мотора",
    "pad.awakeSet": "Пад больше не будет засыпать",
    "pad.sleep": "Сон",
    "pad.sleepHint":
      "Спящий пад полностью исчезает с USB: с ним нельзя связаться, даже чтобы разбудить. Вернуть его может только нажатие кнопки.",
    "pad.keepAwake": "Не давать паду засыпать",
    "pad.sleepAfter": "Сон через 30 мин",

    "trig.title": "Адаптивные курки",
    "trig.sub": "Моторы курков повторяют рукояти, с силой по глубине нажатия",
    "trig.running": "движок работает",
    "trig.stopped": "движок остановлен",
    "trig.honest": "Честно о том, что это",
    "trig.honestHint":
      "Это вибромоторы, а не силовые курки: ничего не давит на палец, как у DualSense. Зато они переносят вибрацию рукоятей в курки, усиливаются с нажатием, щёлкают как механизм чуть дальше середины и бьют на резком всплеске — а это и есть почти всё, что делает курок «живым».",
    "trig.enabled": "Вибрация курков",
    "trig.enabledHint": "Выкл: курки молчат, вибрируют только рукояти.",
    "trig.gain": "Сила",
    "trig.touch": "Сила при лёгком касании",
    "trig.full": "Полная сила с глубины",
    "trig.idle": "Отпущенный курок (дребезг)",
    "trig.cross": "Подмес соседней рукояти",
    "trig.floor": "Игнорировать вибрацию ниже",
    "trig.click": "Щелчок спуска",
    "trig.clickHint":
      "Короткий жёсткий толчок, когда курок проходит указанную глубину — ощущение сработавшего механизма. Срабатывает только пока игра вибрирует, так что в меню тихо.",
    "trig.clickAt": "Глубина щелчка",
    "trig.clickLevel": "Сила щелчка",
    "trig.accent": "Удар на всплеск",
    "trig.accentHint":
      "Резкий рост вибрации игры на миг выбивает оба курка на полную — ощущение выстрела или удара.",
    "trig.testFull": "Тест: полная",
    "trig.testLight": "Тест: слабая",
    "trig.preset": "Обычные",
    "trig.presetShooter": "Шутер",
    "trig.presetRacing": "Гонки",
    "trig.presetQuiet": "Тихие",
    "trig.engine": "Движок",
    "trig.engineLinux":
      "В Linux уровни берутся из пробы на драйвере контроллера в ядре, поэтому между игрой и падом ничего нет. Движок крутится в маленькой root-службе, интерфейс только передаёт ей настройки.",
    "trig.engineWindows":
      "В Windows уровни приходят от виртуального пада Xbox 360: игра говорит с ним, приложение слышит вибрацию и передаёт её настоящему контроллеру.",
    "trig.frames": "Кадров отправлено",
    "trig.events": "Событий игры",
    "trig.source": "Источник",
    "trig.saved": "Настройки курков применены",

    "prof.title": "Профили",
    "prof.sub": "Собственный ремап пада — записывается в контроллер, а не в приложение",
    "prof.active": "активен",
    "prof.why": "Почему это правильный ремап",
    "prof.whyHint":
      "Привязка, записанная здесь, живёт в памяти пада. Она работает без запущенного софта, на любой ОС и переживает переподключение — и это единственный способ переназначить M1–M4, C, Z, LM, RM и O, потому что до системы эти кнопки не доходят как отдельные события.",
    "prof.slots": "Слоты",
    "prof.makeActive": "Сделать слот активным",
    "prof.remap": "Переназначение кнопок",
    "prof.remapHint":
      "Девять кнопок ниже есть только на паде. Остальные доходят до системы напрямую и переназначаются играми или приложением.",
    "prof.write": "Записать в пад",
    "prof.discard": "Отменить, перечитать",
    "prof.written": "Профиль записан в пад",

    "light.title": "Подсветка пада",
    "light.sub": "Кольцо на контроллере, включая мигание при низком заряде",
    "light.off": "полностью выключена",
    "light.lit": "горит",
    "light.turnOff": "Выключить подсветку",
    "light.turnOffHint":
      "Один чёрный кадр при нулевой яркости. Пад не генерирует свет, а проигрывает записанные кадры, поэтому такой кадр — это «ничего» — и красному миганию при разряде тоже не на чем мигать.",
    "light.readCurrent": "Прочитать текущее",
    "light.now": "Что сейчас с кольцом",
    "light.brightness": "Яркость",
    "light.mode": "Режим",
    "light.leds": "Светодиодов",
    "light.colour": "Цвет и яркость",
    "light.solid": "Ровный",
    "light.rainbow": "Радуга",
    "light.blinkNote": "Про мигание при разряде",
    "light.blinkHint":
      "Мигание рисует собственный LED-контроллер пада при низком заряде, и ни одна команда в SDK, приложении производителя или в известном сообществу пространстве регистров его не отключает. Два честных варианта: выключить подсветку полностью — мигания не будет, или оставить свет и смириться с миганием.",

    "dock.title": "Док-станция",
    "dock.sub": "Flydigi CD2 — 162 светодиода, четыре переключателя, состояние заряда",
    "dock.firmware": "Прошивка",
    "dock.padOnDock": "Пад на доке",
    "dock.lightingNow": "Подсветка сейчас",
    "dock.switches": "Переключатели",
    "dock.powerDisplay": "Индикация заряда",
    "dock.powerDisplayHint": "Проигрывать анимацию зарядки, пока контроллер стоит на доке.",
    "dock.ledSync": "Синхронизация подсветки",
    "dock.ledSyncHint": "Держать цвет дока в такт с контроллером.",
    "dock.sleepCharging": "Гаснуть при зарядке",
    "dock.sleepChargingHint":
      "Производитель называет это \"Intelligent start\". На деле это выключает подсветку у обоих устройств, пока контроллер стоит на доке.",
    "dock.closeWithSystem": "Гаснуть с компьютером",
    "dock.closeWithSystemHint": "Выключать подсветку дока при выключении компьютера.",
    "dock.lighting": "Подсветка",
    "dock.lightingHint":
      "Док проигрывает кадры, а не генерирует их, поэтому каждый эффект строится здесь и загружается — несколько сотен пакетов, пара секунд.",
    "dock.brightness": "Яркость",
    "dock.period": "Интервал кадра",
    "dock.colours": "Цвета",
    "dock.coloursHint": "Второй цвет используется эффектами «волна» и «диагональ».",
    "dock.sparkFix": "Убрать зелёные искры",
    "dock.sparkFixHint":
      "Каждый ненулевой канал держится на 32 или выше. Ниже этого три кристалла в светодиоде видны неравномерно и зелёный зажигается первым, поэтому затухающая анимация показывает движущиеся зелёные точки вместо плавного затухания.",
    "dock.applyLighting": "Применить подсветку",
    "dock.cat": "Котик",
    "dock.clock": "Часы",
    "dock.lightOff": "Выключить свет",

    "btn.title": "Кнопки",
    "btn.sub": "Любая кнопка пада на любую клавишу, медиа-клавишу, клик мыши или макрос",
    "btn.remapping": "Переназначение",
    "btn.remappingHint": "Выкл — пад остаётся как был: каждая кнопка доходит до игры через XInput.",
    "btn.newBinding": "Новая привязка",
    "btn.padButton": "Кнопка на паде",
    "btn.does": "Делает",
    "btn.key": "Клавиша",
    "btn.keys": "Клавиши",
    "btn.mediaKey": "Медиа-клавиша",
    "btn.mouseAction": "Действие мыши",
    "btn.onlyWhileHolding": "Только пока зажата",
    "btn.layerHint": "Необязательная кнопка-слой: привязка срабатывает только пока она зажата.",
    "btn.add": "Добавить привязку",
    "btn.bindings": "Привязки",
    "btn.nothingBound": "Пока ничего не привязано.",
    "btn.remove": "Удалить",
    "btn.howReads": "Как читается пад",
    "btn.howReadsHint":
      "Ввод читается из того же узла, что и у игры, поэтому пад никогда не переключается в свой особый режим. Для системы вывод — настоящая клавиатура и мышь, поэтому игра его видит и окну не нужно быть в фокусе.",

    "motion.title": "Гироскоп",
    "motion.sub": "Почему его нет и что для этого нужно",
    "motion.unavailable": "недоступно на этой прошивке",
    "motion.short": "Коротко",
    "motion.shortHint":
      "Гироскоп работает — я его прочитал с этого пада. Не работает другое: добраться до него, не сломав контроллер.",
    "motion.why": "Почему",
    "motion.whyHint":
      "Датчик движения и дополнительные кнопки живут на втором канале, для которого пад надо перевести в режим сырых данных. На Vader 5 Pro этот режим выключает его как контроллер: пад шлёт движение и нулевые кнопки, а узел XInput не отдаёт вообще ничего, и Steam теряет пад до переподключения.",

    "lab.title": "Моторы",
    "lab.sub": "Проверить каждый из четырёх моторов отдельно",
    "lab.oneAtATime": "По одному мотору",
    "lab.hint": "Полезно, когда курок кажется мёртвым: сразу видно, молчит мотор или настройка.",
    "lab.leftGrip": "Левая рукоять",
    "lab.rightGrip": "Правая рукоять",
    "lab.leftTrigger": "Левый курок",
    "lab.rightTrigger": "Правый курок",
    "lab.sendAll": "Все четыре",
    "lab.only": "Только",

    "about.title": "О программе",
    "about.sub": "FlyHub 0.1.0 — открытый код, MIT",
    "about.what": "Что она делает",
    "about.devices": "Устройства на этой машине",
    "about.nothingAttached": "Сейчас ничего от Flydigi не подключено.",
    "about.notAffiliated": "Не связана с производителем",
  },
} as const;

export type Key = keyof (typeof strings)["en"];

/// A tiny store: the app holds one of these and passes `t` down, so every page
/// reacts to a language change without reloading.
class I18n {
  lang = $state<Lang>("en");

  constructor() {
    const saved = localStorage.getItem("flyhub.lang");
    if (saved === "ru" || saved === "en") this.lang = saved;
    else this.lang = navigator.language.startsWith("ru") ? "ru" : "en";
  }

  set(lang: Lang) {
    this.lang = lang;
    localStorage.setItem("flyhub.lang", lang);
  }

  t = (key: Key, ...args: (string | number)[]) => {
    let text: string = strings[this.lang][key] ?? strings.en[key] ?? key;
    for (const [i, value] of args.entries()) {
      text = text.replace(`{${i}}`, String(value));
    }
    return text;
  };
}

export const i18n = new I18n();

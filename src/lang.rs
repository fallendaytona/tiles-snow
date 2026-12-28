//! The words of the menu in other languages. English is the text in the code; every other column is a translation of it.
//! A word missing here stays English, so a new setting never breaks the menu.

use crate::settings;
use std::fs;

/// The language names, as each language writes its own
pub const NAMES: [&str; 5] = ["English", "Русский", "Deutsch", "Français", "Español"];

/// The English word, then Russian, German, French and Spanish
const TABLE: &[[&str; 5]] = &[
    // Tabs and the head of each page
    ["Presets", "Пресеты", "Vorgaben", "Préréglages", "Ajustes"],
    ["Fall", "Падение", "Fallen", "Chute", "Caída"],
    ["Look", "Вид", "Aussehen", "Apparence", "Aspecto"],
    ["8-Bit", "8-бит", "8-Bit", "8 bits", "8 bits"],
    ["Wind", "Ветер", "Wind", "Vent", "Viento"],
    ["Piles", "Сугробы", "Haufen", "Congères", "Montones"],
    ["Mouse", "Мышь", "Maus", "Souris", "Ratón"],
    ["Screen", "Экран", "Bildschirm", "Écran", "Pantalla"],
    ["System", "Система", "System", "Système", "Sistema"],
    ["One-click looks, and places to keep your own.", "Готовые виды в один клик и места для своих.", "Looks per Klick, und Plätze für eigene.", "Des looks en un clic, et des places pour les vôtres.", "Estilos de un clic, y sitios para guardar los tuyos."],
    ["How much snow falls, how fast, and along which path.", "Сколько снега падает, как быстро и по какому пути.", "Wie viel Schnee fällt, wie schnell und auf welchem Weg.", "Quelle quantité de neige tombe, à quelle vitesse et sur quelle trajectoire.", "Cuánta nieve cae, a qué velocidad y por qué camino."],
    ["Shape, size and color of the smooth flakes.", "Форма, размер и цвет гладких снежинок.", "Form, Größe und Farbe der glatten Flocken.", "Forme, taille et couleur des flocons lisses.", "Forma, tamaño y color de los copos suaves."],
    ["Flakes grown at random out of single pixels.", "Снежинки, случайно выросшие из отдельных пикселей.", "Zufällig aus einzelnen Pixeln gewachsene Flocken.", "Flocons formés au hasard à partir de pixels isolés.", "Copos formados al azar a partir de píxeles sueltos."],
    ["Steady wind, gusts, and wind that follows your music.", "Ровный ветер, порывы и ветер, который следует за музыкой.", "Stetiger Wind, Böen und Wind, der deiner Musik folgt.", "Vent régulier, rafales, et vent qui suit votre musique.", "Viento constante, ráfagas y viento que sigue tu música."],
    ["How snow settles on windows and at the bottom of the screen.", "Как снег ложится на окна и внизу экрана.", "Wie sich Schnee auf Fenstern und unten am Bildschirm absetzt.", "Comment la neige se dépose sur les fenêtres et au bas de l'écran.", "Cómo se acumula la nieve en las ventanas y en la parte inferior de la pantalla."],
    ["How the cursor plays with the snow.", "Как курсор играет со снегом.", "Wie der Mauszeiger mit dem Schnee spielt.", "Comment le curseur joue avec la neige.", "Cómo juega el cursor con la nieve."],
    ["Where it snows, how smoothly, and when it gets out of the way.", "Где идёт снег, насколько плавно и когда он уступает место.", "Wo es schneit, wie flüssig, und wann es Platz macht.", "Où il neige, avec quelle fluidité, et quand il s'efface.", "Dónde nieva, con qué suavidad y cuándo se aparta."],
    ["Starting with Windows, cleaning up and quitting.", "Запуск с Windows, очистка и выход.", "Start mit Windows, Aufräumen und Beenden.", "Démarrage avec Windows, nettoyage et fermeture.", "Inicio con Windows, limpieza y salida."],
    ["Starting at login, cleaning up and quitting.", "Запуск при входе, очистка и выход.", "Start bei der Anmeldung, Aufräumen und Beenden.", "Démarrage à la connexion, nettoyage et fermeture.", "Inicio al iniciar sesión, limpieza y salida."],
    // Menu texts
    ["Does nothing while pixel snow falls straight. Turn off Fall Straight in the 8-Bit chapter.", "Ничего не делает, пока пиксельный снег падает прямо. Выключите «Падать прямо» в главе 8-бит.", "Ohne Wirkung, solange Pixelschnee gerade fällt. Schalte »Gerade fallen« im Kapitel 8-Bit aus.", "Sans effet tant que la neige en pixels tombe droit. Désactivez « Chute droite » dans le chapitre 8 bits.", "No hace nada mientras la nieve de píxeles cae recta. Desactiva « Caída recta » en el capítulo 8 bits."],
    ["Point at anything to learn what it does. Type a number for an exact value. Right-click resets.", "Наведите на что угодно, чтобы узнать, что это делает. Введите число для точного значения. Правый клик сбрасывает.", "Zeige auf etwas, um zu erfahren, was es tut. Gib eine Zahl für einen genauen Wert ein. Rechtsklick setzt zurück.", "Pointez n'importe quoi pour savoir ce que cela fait. Tapez un nombre pour une valeur exacte. Clic droit pour réinitialiser.", "Señala cualquier cosa para saber qué hace. Escribe un número para un valor exacto. Clic derecho para restablecer."],
    ["Closes this menu. It keeps snowing; the menu is next to the clock.", "Закрывает меню. Снег продолжает идти; меню находится у часов.", "Schließt dieses Menü. Es schneit weiter; das Menü ist neben der Uhr.", "Ferme ce menu. La neige continue; le menu est à côté de l'horloge.", "Cierra este menú. Sigue nevando; el menú está junto al reloj."],
    ["Closes this menu. It keeps snowing; the menu is in the menu bar.", "Закрывает меню. Снег продолжает идти; меню находится в строке меню.", "Schließt dieses Menü. Es schneit weiter; das Menü ist in der Menüleiste.", "Ferme ce menu. La neige continue; le menu est dans la barre de menus.", "Cierra este menú. Sigue nevando; el menú está en la barra de menús."],
    ["Puts this menu away on the taskbar.", "Убирает это меню на панель задач.", "Legt dieses Menü in die Taskleiste.", "Range ce menu dans la barre des tâches.", "Guarda este menú en la barra de tareas."],
    ["Puts this menu away in the Dock.", "Убирает это меню в Dock.", "Legt dieses Menü ins Dock.", "Range ce menu dans le Dock.", "Guarda este menú en el Dock."],
    ["Fills the screen with this menu, or gives it back its size.", "Заполняет экран этим меню или возвращает ему размер.", "Füllt den Bildschirm mit diesem Menü oder gibt ihm seine Größe zurück.", "Remplit l'écran avec ce menu, ou lui rend sa taille.", "Llena la pantalla con este menú, o le devuelve su tamaño."],
    ["The snow as it is now is not saved anywhere. Press again to replace it, or save it below first.", "Снег в его нынешнем виде нигде не сохранён. Нажмите ещё раз, чтобы заменить, или сначала сохраните ниже.", "Der Schnee, wie er jetzt ist, wird nirgends gespeichert. Drücke noch einmal zum Ersetzen oder speichere ihn vorher unten.", "La neige telle qu'elle est n'est sauvegardée nulle part. Appuyez encore pour remplacer, ou enregistrez-la d'abord ci-dessous.", "La nieve tal como está no se guarda en ningún sitio. Pulsa otra vez para reemplazarla, o guárdala antes abajo."],
    ["Switches everything but the Screen and System chapters to this look.", "Переключает всё, кроме глав «Экран» и «Система», на этот вид.", "Schaltet alles außer den Kapiteln Bildschirm und System auf dieses Aussehen.", "Applique ce look à tout sauf aux chapitres Écran et Système.", "Cambia todo menos los capítulos Pantalla y Sistema a este estilo."],
    ["Brings this saved look back.", "Возвращает этот сохранённый вид.", "Holt dieses gespeicherte Aussehen zurück.", "Rétablit ce look sauvegardé.", "Recupera este estilo guardado."],
    ["Keeps the snow as it is now in this slot.", "Сохраняет снег в его нынешнем виде в этом слоте.", "Speichert den Schnee, wie er jetzt ist, in diesem Platz.", "Enregistre la neige telle qu'elle est dans cet emplacement.", "Guarda la nieve tal como está en esta ranura."],
    ["This saved look will be gone for good. Press again to delete it.", "Этот сохранённый вид будет удалён безвозвратно. Нажмите ещё раз, чтобы удалить.", "Dieses gespeicherte Aussehen wird endgültig gelöscht. Drücke noch einmal zum Löschen.", "Ce look sauvegardé sera définitivement perdu. Appuyez encore pour le supprimer.", "Este estilo guardado se perderá para siempre. Pulsa otra vez para borrarlo."],
    ["Throws this saved look away. It asks first.", "Удаляет этот сохранённый вид. Сначала спросит.", "Wirft dieses gespeicherte Aussehen weg. Es wird vorher gefragt.", "Supprime ce look sauvegardé. Il demande d'abord confirmation.", "Tira este estilo guardado. Pide confirmación antes."],
    ["Grows a new set of random clumps.", "Выращивает новый набор случайных комков.", "Lässt einen neuen Satz zufälliger Klumpen wachsen.", "Fait pousser un nouvel ensemble de grumeaux aléatoires.", "Hace crecer un nuevo conjunto de grumos al azar."],
    ["Starts the snow, without this menu, when you sign in to Windows.", "Запускает снег без этого меню при входе в Windows.", "Startet den Schnee ohne dieses Menü, wenn du dich bei Windows anmeldest.", "Lance la neige, sans ce menu, quand vous vous connectez à Windows.", "Inicia la nieve, sin este menú, al iniciar sesión en Windows."],
    ["Starts the snow, without this menu, when you log in to your Mac.", "Запускает снег без этого меню при входе в Mac.", "Startet den Schnee ohne dieses Menü, wenn du dich an deinem Mac anmeldest.", "Lance la neige, sans ce menu, quand vous vous connectez à votre Mac.", "Inicia la nieve, sin este menú, al iniciar sesión en tu Mac."],
    ["Off hides all snow and uses almost nothing. The piles are still there when it comes back.", "Выкл. скрывает весь снег и почти ничего не расходует. Сугробы останутся на месте.", "Aus blendet allen Schnee aus und verbraucht fast nichts. Die Haufen bleiben erhalten.", "Arrêt masque toute la neige et consomme presque rien. Les congères restent en place.", "Apagado oculta toda la nieve y gasta casi nada. Los montones siguen ahí al volver."],
    ["Removes all snow that is lying around.", "Убирает весь лежащий снег.", "Entfernt den ganzen liegenden Schnee.", "Retire toute la neige au sol.", "Quita toda la nieve que hay acumulada."],
    ["Puts every setting back to how it came. Saved looks stay.", "Сбрасывает все настройки. Виды сохраняются.", "Setzt alle Einstellungen zurück. Gespeicherte bleiben.", "Rétablit tous les réglages. Les looks sauvegardés restent.", "Restablece los ajustes. Los estilos guardados se quedan."],
    ["Stops the snow and closes the app.", "Останавливает снег и закрывает приложение.", "Beendet den Schnee und schließt die App.", "Arrête la neige et ferme l'application.", "Detiene la nieve y cierra la aplicación."],
    // Buttons, labels and notes
    ["Your own looks", "Свои виды", "Eigene Aussehen", "Vos looks", "Tus estilos"],
    ["Empty", "Пусто", "Leer", "Vide", "Vacía"],
    ["Sure?", "Точно?", "Sicher?", "Sûr ?", "¿Seguro?"],
    ["Load", "Загрузить", "Laden", "Charger", "Cargar"],
    ["Save", "Сохранить", "Speichern", "Enregistrer", "Guardar"],
    ["Delete", "Удалить", "Löschen", "Supprimer", "Borrar"],
    ["New Shapes", "Новые формы", "Neue Form", "Autres formes", "Nuevas formas"],
    ["Autostart", "Автозапуск", "Autostart", "Démarrage auto", "Inicio automático"],
    ["Show Snow", "Показывать снег", "Schnee zeigen", "Afficher la neige", "Mostrar nieve"],
    ["Clear Piles", "Убрать сугробы", "Haufen räumen", "Effacer les congères", "Borrar montones"],
    ["Reset All", "Сбросить всё", "Alles zurücksetzen", "Tout réinitialiser", "Restablecer todo"],
    ["Quit", "Выход", "Beenden", "Quitter", "Salir"],
    ["Language", "Язык", "Sprache", "Langue", "Idioma"],
    ["Changes the words of this menu. Presets and saved looks keep their own settings.", "Меняет слова этого меню. Пресеты и сохранённые виды хранят свои настройки.", "Ändert die Wörter dieses Menüs. Voreinstellungen und gespeicherte Aussehen behalten ihre eigenen Einstellungen.", "Change les mots de ce menu. Les préréglages et les looks sauvegardés gardent leurs propres réglages.", "Cambia las palabras de este menú. Los ajustes y estilos guardados conservan sus propios valores."],
    ["Could not save the language", "Не удалось сохранить язык", "Die Sprache konnte nicht gespeichert werden", "Impossible d'enregistrer la langue", "No se pudo guardar el idioma"],
    ["On", "Вкл.", "An", "Marche", "Sí"],
    ["8-bit", "8-бит", "8-Bit", "8 bits", "8 bits"],
    ["24-bit", "24-бит", "24-Bit", "24 bits", "24 bits"],
    ["Could not save your settings", "Не удалось сохранить настройки", "Die Einstellungen konnten nicht gespeichert werden", "Impossible d'enregistrer vos réglages", "No se pudieron guardar tus ajustes"],
    ["FPS", "FPS", "FPS", "IPS", "FPS"],
    ["CPU", "ЦП", "CPU", "CPU", "CPU"],
    ["RAM", "ОЗУ", "RAM", "RAM", "RAM"],
    ["chapter", "глава", "Kapitel", "chapitre", "capítulo"],
    ["choose", "выбрать", "wählen", "choisir", "elegir"],
    ["change", "изменить", "ändern", "modifier", "cambiar"],
    ["reset", "сброс", "zurücksetzen", "réinitialiser", "restablecer"],
    ["close", "закрыть", "schließen", "fermer", "cerrar"],
    ["Saved in slot {}.", "Сохранено в слот {}.", "In Platz {} gespeichert.", "Enregistré dans l'emplacement {}.", "Guardado en la ranura {}."],
    ["Slot {} is empty again.", "Слот {} снова пуст.", "Platz {} ist wieder leer.", "L'emplacement {} est de nouveau vide.", "La ranura {} está vacía otra vez."],
    ["Could not save this look", "Не удалось сохранить вид", "Dieses Aussehen konnte nicht gespeichert werden", "Impossible d'enregistrer ce look", "No se pudo guardar este estilo"],
    ["Could not delete this look", "Не удалось удалить вид", "Dieses Aussehen konnte nicht gelöscht werden", "Impossible de supprimer ce look", "No se pudo borrar este estilo"],
    ["Windows did not allow that", "Windows не разрешила это", "Windows hat das nicht erlaubt", "Windows n'a pas permis cela", "Windows no lo permitió"],
    ["macOS did not allow that", "macOS не разрешила это", "macOS hat das nicht erlaubt", "macOS n'a pas permis cela", "macOS no lo permitió"],
    ["8-bit ", "8-бит ", "8-Bit ", "8 bits ", "8 bits "],
    ["24-bit ", "24-бит ", "24-Bit ", "24 bits ", "24 bits "],
    ["flakes", "снежинок", "Flocken", "flocons", "copos"],
    ["see Startup apps in Task Manager", "см. «Автозагрузка» в Диспетчере задач", "siehe Autostart-Apps im Task-Manager", "voir Applications au démarrage dans le Gestionnaire des tâches", "ver Aplicaciones de inicio en el Administrador de tareas"],
    // Tray menu
    ["Show the menu", "Показать меню", "Menü anzeigen", "Afficher le menu", "Mostrar el menú"],
    ["Quit Tiles Snow", "Выйти из Tiles Snow", "Tiles Snow beenden", "Quitter Tiles Snow", "Salir de Tiles Snow"],
    // Settings: the name of each setting, its help and its choices
    ["Snowing", "Снегопад", "Schneefall", "Neige", "Nevada"],
    ["Snow falls while this is on. Off lets the last flakes land and keeps the piles.", "Снег идёт, пока это включено. Выкл. даёт последним снежинкам упасть и оставляет сугробы.", "Schnee fällt, solange das an ist. Aus lässt die letzten Flocken landen und behält die Haufen.", "La neige tombe tant que c'est activé. Arrêt laisse les derniers flocons se poser et garde les congères.", "La nieve cae mientras esto esté activo. Apagado deja posarse a los últimos copos y conserva los montones."],
    ["Amount", "Количество", "Menge", "Quantité", "Cantidad"],
    ["How much snow is in the air: flakes on a 1920 x 1080 screen. Bigger screens get more.", "Сколько снега в воздухе: снежинок на экране 1920 x 1080. На больших экранах их больше.", "Wie viel Schnee in der Luft ist: Flocken auf einem 1920 x 1080 Bildschirm. Größere Bildschirme bekommen mehr.", "La quantité de neige dans l'air : flocons sur un écran 1920 x 1080. Les grands écrans en reçoivent davantage.", "Cuánta nieve hay en el aire: copos en una pantalla de 1920 x 1080. Las pantallas grandes reciben más."],
    ["Speed", "Скорость", "Geschwindigkeit", "Vitesse", "Velocidad"],
    ["How fast the average flake falls.", "С какой скоростью в среднем падает снежинка.", "Wie schnell die durchschnittliche Flocke fällt.", "La vitesse de chute du flocon moyen.", "A qué velocidad cae el copo medio."],
    ["Speed Mix", "Разброс скорости", "Tempomix", "Mélange vitesse", "Variación"],
    ["How much faster or slower flakes are than each other.", "Насколько снежинки отличаются по скорости друг от друга.", "Wie viel schneller oder langsamer Flocken untereinander sind.", "À quel point les flocons diffèrent en vitesse les uns des autres.", "Cuánto más rápidos o lentos son los copos unos de otros."],
    ["Fall Style", "Стиль падения", "Fallstil", "Style de chute", "Estilo de caída"],
    ["Drift", "Дрейф", "Treiben", "Dérive", "Deriva"],
    ["Flutter", "Порхание", "Flattern", "Voltige", "Revoloteo"],
    ["Spiral", "Спираль", "Spirale", "Spirale", "Espiral"],
    ["Straight", "Прямо", "Gerade", "Droite", "Recta"],
    ["Blizzard", "Метель", "Schneesturm", "Blizzard", "Ventisca"],
    ["The path flakes take on their way down.", "По какому пути снежинки падают вниз.", "Den Weg, den die Flocken nach unten nehmen.", "La trajectoire des flocons pendant leur chute.", "El camino que siguen los copos al bajar."],
    ["Sway Width", "Размах качания", "Schwingweite", "Amplitude", "Amplitud"],
    ["How far flakes swing from side to side.", "Насколько далеко снежинки качаются из стороны в сторону.", "Wie weit die Flocken seitlich schwingen.", "Jusqu'où les flocons se balancent d'un côté à l'autre.", "Hasta dónde se mecen los copos de lado a lado."],
    ["Sway Speed", "Скорость качания", "Schwingtempo", "Cadence", "Ritmo vaivén"],
    ["How quickly flakes swing from side to side.", "Как быстро снежинки качаются из стороны в сторону.", "Wie schnell die Flocken seitlich schwingen.", "La rapidité avec laquelle les flocons se balancent.", "Lo rápido que se mecen los copos de lado a lado."],
    ["Turbulence", "Турбулентность", "Turbulenz", "Turbulence", "Turbulencia"],
    ["Swirling air that makes nearby flakes wander together.", "Завихрения воздуха заставляют соседние снежинки кружиться вместе.", "Wirbelnde Luft, die nahe Flocken gemeinsam umherziehen lässt.", "Un air tourbillonnant qui fait errer ensemble les flocons voisins.", "Aire arremolinado que hace que los copos cercanos vagabundeen juntos."],
    ["In Front", "Перед окнами", "Vor Fenstern", "Devant", "Delante"],
    ["Share of flakes that drift in front of windows.", "Доля снежинок, которые дрейфуют перед окнами.", "Anteil der Flocken, die vor Fenstern treiben.", "Part des flocons qui dérivent devant les fenêtres.", "Parte de los copos que flotan delante de las ventanas."],
    ["Behind", "За окнами", "Hinter Fenstern", "Derrière", "Detrás"],
    ["Share that slips behind windows and lands at the bottom. The rest lands on windows.", "Доля, которая скользит за окна и падает внизу. Остальные ложатся на окна.", "Anteil, der hinter Fenster rutscht und unten landet. Der Rest landet auf Fenstern.", "Part qui glisse derrière les fenêtres et tombe en bas. Le reste se pose sur les fenêtres.", "Parte que se desliza detrás de las ventanas y cae abajo. El resto cae sobre las ventanas."],
    ["Shape", "Форма", "Form", "Forme", "Forma"],
    ["Soft", "Мягкая", "Weich", "Douce", "Suave"],
    ["Round", "Круглая", "Rund", "Ronde", "Redonda"],
    ["Crystal", "Кристалл", "Kristall", "Cristal", "Cristal"],
    ["Mix", "Смесь", "Mix", "Mélange", "Mezcla"],
    ["Flake shape when pixel snow is off. Mix turns the big ones into crystals.", "Форма снежинки, когда пиксельный снег выключен. Смесь превращает крупные в кристаллы.", "Flockenform, wenn Pixelschnee aus ist. Mix macht die großen zu Kristallen.", "Forme des flocons quand la neige en pixels est éteinte. Mélange transforme les gros en cristaux.", "Forma de los copos cuando la nieve de píxeles está apagada. Mezcla convierte los grandes en cristales."],
    ["Smallest", "Наименьшие", "Kleinste", "Plus petits", "Más pequeños"],
    ["Size of the smallest flakes.", "Размер самых маленьких снежинок.", "Größe der kleinsten Flocken.", "Taille des plus petits flocons.", "Tamaño de los copos más pequeños."],
    ["Biggest", "Наибольшие", "Größte", "Plus gros", "Más grandes"],
    ["Size of the biggest flakes.", "Размер самых больших снежинок.", "Größe der größten Flocken.", "Taille des plus gros flocons.", "Tamaño de los copos más grandes."],
    ["Opacity", "Непрозрачность", "Deckkraft", "Opacité", "Opacidad"],
    ["How solid flakes look, pixel snow included.", "Насколько плотными выглядят снежинки, включая пиксельный снег.", "Wie fest die Flocken aussehen, auch Pixelschnee.", "À quel point les flocons paraissent pleins, neige en pixels comprise.", "Lo sólidos que se ven los copos, incluida la nieve de píxeles."],
    ["Depth", "Глубина", "Tiefe", "Profondeur", "Profundidad"],
    ["Makes small flakes fainter and slower, as if they were far away.", "Делает мелкие снежинки бледнее и медленнее, как будто они далеко.", "Macht kleine Flocken blasser und langsamer, als wären sie weit weg.", "Rend les petits flocons plus pâles et plus lents, comme s'ils étaient loin.", "Hace los copos pequeños más tenues y lentos, como si estuvieran lejos."],
    ["Spin", "Вращение", "Drehung", "Rotation", "Giro"],
    ["How fast crystals turn.", "С какой скоростью вращаются кристаллы.", "Wie schnell sich Kristalle drehen.", "La vitesse de rotation des cristaux.", "A qué velocidad giran los cristales."],
    ["Twinkle", "Мерцание", "Funkeln", "Scintillement", "Destello"],
    ["Makes flakes glint as they fall, pixel snow included.", "Заставляет снежинки блестеть при падении, включая пиксельный снег.", "Lässt Flocken beim Fallen glitzern, auch Pixelschnee.", "Fait scintiller les flocons en tombant, neige en pixels comprise.", "Hace que los copos brillen al caer, incluida la nieve de píxeles."],
    ["Color A", "Цвет A", "Farbe A", "Couleur A", "Color A"],
    ["Each flake gets a random mix of color A and color B.", "Каждая снежинка получает случайную смесь цветов A и B.", "Jede Flocke bekommt eine zufällige Mischung aus Farbe A und B.", "Chaque flocon reçoit un mélange aléatoire des couleurs A et B.", "Cada copo recibe una mezcla al azar de los colores A y B."],
    ["Color B", "Цвет B", "Farbe B", "Couleur B", "Color B"],
    ["Pixel Snow", "Пиксельный снег", "Pixelschnee", "Neige en pixels", "Nieve de píxeles"],
    ["Off", "Выкл.", "Aus", "Arrêt", "Apagado"],
    ["8-bit: flat pixels from a 256-color palette. 24-bit: each pixel gets its own shade. Off: smooth flakes.", "8-бит: плоские пиксели из палитры 256 цветов. 24-бит: каждый пиксель своего оттенка. Выкл.: гладкие снежинки.", "8-Bit: flache Pixel aus einer 256-Farben-Palette. 24-Bit: jedes Pixel bekommt einen eigenen Ton. Aus: glatte Flocken.", "8 bits : pixels plats d'une palette de 256 couleurs. 24 bits : chaque pixel a sa nuance. Arrêt : flocons lisses.", "8 bits: píxeles planos de una paleta de 256 colores. 24 bits: cada píxel tiene su propio tono. Apagado: copos suaves."],
    ["Fall Straight", "Падать прямо", "Gerade fallen", "Chute droite", "Caída recta"],
    ["Clumps fall straight down. Off lets sway, swirls, wind and music move them sideways.", "Комки падают прямо вниз. Выкл. позволяет качанию, завихрениям, ветру и музыке двигать их в стороны.", "Klumpen fallen gerade nach unten. Aus lässt Schwingen, Wirbel, Wind und Musik sie seitlich bewegen.", "Les grumeaux tombent droit. Arrêt laisse le balancement, les tourbillons, le vent et la musique les déplacer de côté.", "Los grumos caen rectos. Apagado deja que el vaivén, los remolinos, el viento y la música los muevan de lado."],
    ["Pixel Size", "Размер пикселя", "Pixelgröße", "Taille des pixels", "Tamaño de píxel"],
    ["Size of one pixel, in flakes and in piles.", "Размер одного пикселя в снежинках и сугробах.", "Größe eines Pixels, in Flocken und Haufen.", "Taille d'un pixel, dans les flocons et les congères.", "Tamaño de un píxel, en copos y montones."],
    [" pixels", " пикс.", " Pixel", " pixels", " píxeles"],
    ["Pixels across the smallest clumps.", "Пикселей в поперечнике у самых маленьких комков.", "Pixel quer über die kleinsten Klumpen.", "Pixels de large pour les plus petits grumeaux.", "Píxeles de ancho en los grumos más pequeños."],
    ["Pixels across the biggest clumps.", "Пикселей в поперечнике у самых больших комков.", "Pixel quer über die größten Klumpen.", "Pixels de large pour les plus gros grumeaux.", "Píxeles de ancho en los grumos más grandes."],
    ["Roughness", "Неровность", "Rauheit", "Irrégularité", "Rugosidad"],
    ["0 grows neat round clumps, 100 grows wild uneven ones.", "0 даёт аккуратные круглые комки, 100 дикие неровные.", "0 wächst ordentliche runde Klumpen, 100 wilde unebene.", "0 donne de nets grumeaux ronds, 100 de sauvages et irréguliers.", "0 crea grumos redondos y ordenados, 100 los crea salvajes e irregulares."],
    ["Shading", "Затенение", "Schattierung", "Ombrage", "Sombreado"],
    ["How much each pixel varies between the two colors below.", "Насколько каждый пиксель отличается между двумя цветами ниже.", "Wie stark jedes Pixel zwischen den beiden Farben unten variiert.", "À quel point chaque pixel varie entre les deux couleurs ci-dessous.", "Cuánto varía cada píxel entre los dos colores de abajo."],
    ["Light Color", "Цвет света", "Lichtfarbe", "Couleur claire", "Color claro"],
    ["Color of the lit side of a clump.", "Цвет освещённой стороны комка.", "Farbe der beleuchteten Seite eines Klumpens.", "Couleur du côté éclairé d'un grumeau.", "Color del lado iluminado de un grumo."],
    ["Shade Color", "Цвет тени", "Schattenfarbe", "Couleur d'ombre", "Color de sombra"],
    ["Color of the shaded side of a clump.", "Цвет затенённой стороны комка.", "Farbe der beschatteten Seite eines Klumpens.", "Couleur du côté ombragé d'un grumeau.", "Color del lado en sombra de un grumo."],
    ["Shape Motion", "Влияние формы", "Formbewegung", "Effet de forme", "Efecto de forma"],
    ["How much a clump's shape decides its fall: wide ones sink slowly, dense ones drop.", "Насколько форма комка решает его падение: широкие тонут медленно, плотные падают.", "Wie sehr die Form eines Klumpens den Fall bestimmt: breite sinken langsam, dichte fallen.", "À quel point la forme d'un grumeau décide de sa chute : les larges coulent lentement, les denses tombent.", "Cuánto decide la forma de un grumo su caída: los anchos se hunden despacio, los densos caen."],
    ["Lets clumps turn. 0 keeps their pixels upright.", "Позволяет комкам вращаться. 0 держит их пиксели прямо.", "Lässt Klumpen sich drehen. 0 hält ihre Pixel aufrecht.", "Laisse les grumeaux tourner. 0 garde leurs pixels droits.", "Permite que los grumos giren. 0 mantiene sus píxeles derechos."],
    ["Steady Wind", "Постоянный ветер", "Stetiger Wind", "Vent constant", "Viento constante"],
    ["Constant wind. Below zero blows left, above zero blows right.", "Постоянный ветер. Ниже нуля дует влево, выше нуля - вправо.", "Konstanter Wind. Unter null weht er nach links, über null nach rechts.", "Vent constant. En dessous de zéro il souffle à gauche, au-dessus à droite.", "Viento constante. Bajo cero sopla a la izquierda, sobre cero a la derecha."],
    ["Gusts", "Порывы", "Böen", "Rafales", "Ráfagas"],
    ["Now and then a gust bends the snowfall.", "Время от времени порыв сгибает снегопад.", "Ab und zu biegt eine Böe den Schneefall.", "De temps en temps une rafale courbe la chute de neige.", "De vez en cuando una ráfaga dobla la nevada."],
    ["Gust Power", "Сила порывов", "Böenstärke", "Force des rafales", "Fuerza ráfagas"],
    ["How hard gusts blow.", "Насколько сильно дуют порывы.", "Wie stark die Böen wehen.", "La force des rafales.", "Con qué fuerza soplan las ráfagas."],
    ["Gust Every", "Порыв каждые", "Böe alle", "Rafale toutes les", "Ráfaga cada"],
    ["Average time between gusts.", "Среднее время между порывами.", "Durchschnittliche Zeit zwischen den Böen.", "Temps moyen entre deux rafales.", "Tiempo medio entre ráfagas."],
    ["Blow Piles", "Сдувать сугробы", "Haufen wegblasen", "Soulever", "Soplar montones"],
    ["How much loose snow a gust lifts off the piles.", "Сколько рыхлого снега порыв сдувает с сугробов.", "Wie viel loser Schnee eine Böe von den Haufen hebt.", "Quelle quantité de neige meuble une rafale soulève des congères.", "Cuánta nieve suelta levanta una ráfaga de los montones."],
    ["Music Wind", "Ветер под музыку", "Musikwind", "Vent musical", "Viento musical"],
    ["The wind moves to the beat of whatever this PC is playing. Nothing is recorded.", "Ветер движется в такт тому, что играет на этом ПК. Ничего не записывается.", "Der Wind bewegt sich im Takt von dem, was dieser PC abspielt. Nichts wird aufgezeichnet.", "Le vent suit le rythme de ce que joue ce PC. Rien n'est enregistré.", "El viento se mueve al ritmo de lo que suena en este PC. No se graba nada."],
    ["The wind moves to the beat of whatever this Mac is playing. Nothing is recorded.", "Ветер движется в такт тому, что играет на этом Mac. Ничего не записывается.", "Der Wind bewegt sich im Takt von dem, was dieser Mac abspielt. Nichts wird aufgezeichnet.", "Le vent suit le rythme de ce que joue ce Mac. Rien n'est enregistré.", "El viento se mueve al ritmo de lo que suena en este Mac. No se graba nada."],
    ["Music Power", "Сила музыки", "Musikstärke", "Puissance musicale", "Potencia musical"],
    ["How hard the beat moves the snow.", "Насколько сильно ритм двигает снег.", "Wie stark der Beat den Schnee bewegt.", "La force avec laquelle le rythme déplace la neige.", "Con qué fuerza el ritmo mueve la nieve."],
    ["On the Beat", "На ритм", "Auf den Beat", "Sur le rythme", "Al ritmo"],
    ["Sway", "Качание", "Schwingen", "Balancement", "Vaivén"],
    ["Push", "Толчок", "Schieben", "Poussée", "Empuje"],
    ["Bounce", "Подпрыгивание", "Hüpfen", "Rebond", "Rebote"],
    ["Sway swaps sides, Push blows one way, Bounce makes flakes hop.", "Качание меняет стороны, Толчок дует в одну сторону, Подпрыгивание заставляет снежинки прыгать.", "Schwingen wechselt die Seiten, Schieben bläst in eine Richtung, Hüpfen lässt Flocken springen.", "Le balancement change de côté, la poussée souffle dans un sens, le rebond fait sauter les flocons.", "El vaivén cambia de lado, el empuje sopla en una dirección, el rebote hace saltar los copos."],
    ["On Windows", "На окнах", "Auf Fenstern", "Sur les fenêtres", "En ventanas"],
    ["Snow piles up on top of open windows.", "Снег скапливается сверху на открытых окнах.", "Schnee häuft sich oben auf offenen Fenstern.", "La neige s'accumule sur le dessus des fenêtres ouvertes.", "La nieve se acumula encima de las ventanas abiertas."],
    ["At Bottom", "Внизу", "Unten", "En bas", "Abajo"],
    ["Snow piles up at the bottom of the screen.", "Снег скапливается внизу экрана.", "Schnee häuft sich unten am Bildschirm.", "La neige s'accumule au bas de l'écran.", "La nieve se acumula en la parte inferior de la pantalla."],
    ["Bottom Is", "Низ экрана", "Unterkante ist", "Le bas est", "La parte inferior es"],
    ["Taskbar", "Панель задач", "Taskleiste", "Barre des tâches", "Barra de tareas"],
    ["Dock", "Dock", "Dock", "Dock", "Dock"],
    ["Screen Edge", "Край экрана", "Bildschirmrand", "Bord de l'écran", "Borde de la pantalla"],
    ["Rest on the taskbar, or build from the last row of pixels and cover it.", "Лежать на панели задач или нарастать от последней строки пикселей и закрывать её.", "Auf der Taskleiste liegen oder von der letzten Pixelreihe aus aufbauen und sie verdecken.", "Reposer sur la barre des tâches, ou s'accumuler depuis la dernière rangée de pixels en la recouvrant.", "Descansar en la barra de tareas, o crecer desde la última fila de píxeles y cubrirla."],
    ["Lie on the Dock and fall past its sides, or only build from the last row of pixels, behind the Dock.", "Лежать на Dock и падать мимо его краёв, или нарастать от последней строки пикселей за Dock.", "Auf dem Dock liegen und an seinen Seiten vorbeifallen, oder nur von der letzten Pixelreihe aus hinter dem Dock aufbauen.", "Reposer sur le Dock et tomber sur ses côtés, ou s'accumuler seulement depuis la dernière rangée de pixels, derrière le Dock.", "Descansar sobre el Dock y caer por sus lados, o crecer solo desde la última fila de píxeles, detrás del Dock."],
    ["Build-up", "Нарастание", "Aufbau", "Accumulation", "Acumulación"],
    ["How quickly landed snow adds up.", "Как быстро нападавший снег накапливается.", "Wie schnell sich gelandeter Schnee aufbaut.", "À quelle vitesse la neige tombée s'accumule.", "A qué velocidad se acumula la nieve caída."],
    ["Window Depth", "Глубина на окнах", "Tiefe auf Fenstern", "Épaisseur", "Espesor ventanas"],
    ["Deepest pile on a window.", "Самый глубокий сугроб на окне.", "Tiefster Haufen auf einem Fenster.", "Le plus profond amas sur une fenêtre.", "El montón más profundo sobre una ventana."],
    ["Bottom Depth", "Глубина внизу", "Tiefe unten", "Profondeur en bas", "Profundidad abajo"],
    ["Deepest pile at the bottom of the screen.", "Самый глубокий сугроб внизу экрана.", "Tiefster Haufen unten am Bildschirm.", "Le plus profond amas au bas de l'écran.", "El montón más profundo en la parte inferior de la pantalla."],
    ["Steepness", "Крутизна", "Steilheit", "Pente", "Inclinación"],
    ["Slope at which piles start to slide.", "Наклон, при котором сугробы начинают сползать.", "Neigung, bei der Haufen zu rutschen beginnen.", "Pente à partir de laquelle les congères commencent à glisser.", "Pendiente a partir de la cual los montones empiezan a deslizarse."],
    ["Melting", "Таяние", "Schmelzen", "Fonte", "Derretimiento"],
    ["How fast piles melt away. 0 keeps them forever.", "С какой скоростью сугробы тают. 0 - держать вечно.", "Wie schnell die Haufen schmelzen. 0 behält sie für immer.", "À quelle vitesse les congères fondent. 0 les garde pour toujours.", "A qué velocidad se derriten los montones. 0 los conserva para siempre."],
    ["Shake Loose", "Стряхивание", "Abschütteln", "Secouer", "Desprender"],
    ["How easily snow falls off a window you drag. 0 glues it on.", "Насколько легко снег слетает с перетаскиваемого окна. 0 - приклеивает.", "Wie leicht Schnee von einem gezogenen Fenster fällt. 0 klebt ihn fest.", "À quel point la neige tombe facilement d'une fenêtre que vous déplacez. 0 la colle.", "Lo fácil que cae la nieve de una ventana que arrastras. 0 la pega."],
    ["Top Color", "Цвет верха", "Oberfarbe", "Couleur du dessus", "Color superior"],
    ["Color of fresh snow on the surface of a pile.", "Цвет свежего снега на поверхности сугроба.", "Farbe von frischem Schnee auf der Oberfläche eines Haufens.", "Couleur de la neige fraîche à la surface d'un amas.", "Color de la nieve fresca en la superficie de un montón."],
    ["Deep Color", "Цвет глубины", "Tiefenfarbe", "Couleur profonde", "Color profundo"],
    ["Color of the snow deep inside a pile.", "Цвет снега глубоко внутри сугроба.", "Farbe des Schnees tief im Inneren eines Haufens.", "Couleur de la neige au centre d'un amas.", "Color de la nieve en el interior de un montón."],
    ["Mouse Play", "Игра с мышью", "Mausspiel", "Jeu de souris", "Juego con el ratón"],
    ["The cursor pushes flakes around.", "Курсор разгоняет снежинки.", "Der Mauszeiger schiebt Flocken herum.", "Le curseur pousse les flocons.", "El cursor empuja los copos."],
    ["Reach", "Радиус", "Reichweite", "Portée", "Alcance"],
    ["How close flakes must be to feel the cursor.", "Насколько близко должны быть снежинки, чтобы почувствовать курсор.", "Wie nah Flocken sein müssen, um den Zeiger zu spüren.", "À quelle distance les flocons doivent être pour sentir le curseur.", "Lo cerca que deben estar los copos para notar el cursor."],
    ["How hard the cursor pushes flakes.", "Как сильно курсор толкает снежинки.", "Wie stark der Zeiger Flocken schiebt.", "La force avec laquelle le curseur pousse les flocons.", "Con qué fuerza empuja el cursor los copos."],
    ["Sweep Piles", "Сметать сугробы", "Haufen wegfegen", "Balayer amas", "Barrer montones"],
    ["Moving the cursor through a pile plows the snow along.", "Проведя курсором через сугроб, вы сгребаете снег.", "Den Zeiger durch einen Haufen zu ziehen schiebt den Schnee mit.", "Faire passer le curseur dans un amas pousse la neige devant lui.", "Mover el cursor por un montón arrastra la nieve."],
    ["Frame Rate", "Частота кадров", "Bildrate", "Fréquence d'images", "Cuadros/s"],
    ["Lower is lighter on the PC. Max uses everything the monitor can show.", "Ниже - легче для ПК. Max использует всё, что может показать монитор.", "Niedriger schont den PC. Max nutzt alles, was der Monitor zeigen kann.", "Plus bas est plus léger pour le PC. Max utilise tout ce que l'écran peut afficher.", "Más bajo es más ligero para el PC. Max usa todo lo que puede mostrar la pantalla."],
    ["Lower is lighter on the Mac. Max uses everything the monitor can show.", "Ниже - легче для Mac. Max использует всё, что может показать монитор.", "Niedriger schont den Mac. Max nutzt alles, was der Monitor zeigen kann.", "Plus bas est plus léger pour le Mac. Max utilise tout ce que l'écran peut afficher.", "Más bajo es más ligero para el Mac. Max usa todo lo que puede mostrar la pantalla."],
    ["Monitors", "Мониторы", "Monitore", "Écrans", "Monitores"],
    ["All", "Все", "Alle", "Tous", "Todos"],
    ["Main Only", "Только основной", "Nur Hauptmonitor", "Principal seulement", "Solo principal"],
    ["Which screens it snows on.", "На каких экранах идёт снег.", "Auf welchen Bildschirmen es schneit.", "Sur quels écrans il neige.", "En qué pantallas nieva."],
    ["If Maximized", "Если развёрнуто", "Bei Maximierung", "Si maximisée", "Si está maximizada"],
    ["Light Snow", "Слабый снег", "Leichter Schnee", "Neige légère", "Nieve ligera"],
    ["Full Snow", "Полный снег", "Voller Schnee", "Neige pleine", "Nieve completa"],
    ["Hide", "Скрыть", "Ausblenden", "Masquer", "Ocultar"],
    ["What happens on a screen where a window is maximized.", "Что происходит на экране, где окно развёрнуто.", "Was auf einem Bildschirm passiert, auf dem ein Fenster maximiert ist.", "Ce qui se passe sur un écran où une fenêtre est maximisée.", "Qué pasa en una pantalla donde una ventana está maximizada."],
    ["Pause in Games", "Пауза в играх", "Pause bei Spielen", "Pause dans les jeux", "Pausa en juegos"],
    ["Hides the snow while a game or video fills the screen.", "Скрывает снег, пока игра или видео занимают экран.", "Blendet den Schnee aus, während ein Spiel oder Video den Bildschirm füllt.", "Masque la neige pendant qu'un jeu ou une vidéo remplit l'écran.", "Oculta la nieve mientras un juego o un vídeo llena la pantalla."],
    ["Hide on Share", "Скрыть от показа", "Beim Teilen aus", "Cacher au partage", "Ocultar compartir"],
    ["Keeps the snow out of screen sharing, screenshots and recordings. You still see it.", "Не даёт снегу попасть в демонстрацию экрана, скриншоты и записи. Вы его видите.", "Hält den Schnee aus Bildschirmfreigaben, Screenshots und Aufnahmen. Du siehst ihn weiterhin.", "Garde la neige hors des partages d'écran, captures et enregistrements. Vous la voyez toujours.", "Mantiene la nieve fuera de compartir pantalla, capturas y grabaciones. Tú sigues viéndola."],
    ["Menu Zoom", "Масштаб меню", "Menü-Zoom", "Zoom du menu", "Zoom del menú"],
    ["How big the letters and buttons of this menu are. 100% follows Windows scaling.", "Насколько крупны буквы и кнопки этого меню. 100% следует масштабу Windows.", "Wie groß die Schrift und die Knöpfe dieses Menüs sind. 100 % folgt der Windows-Skalierung.", "Taille des lettres et des boutons de ce menu. 100 % suit la mise à l'échelle de Windows.", "Tamaño de las letras y botones de este menú. 100 % sigue la escala de Windows."],
    ["How big the letters and buttons of this menu are.", "Насколько крупны буквы и кнопки этого меню.", "Wie groß die Schrift und die Knöpfe dieses Menüs sind.", "Taille des lettres et des boutons de ce menu.", "Tamaño de las letras y botones de este menú."],
    // Choices
    ["60", "60", "60", "60", "60"],
    ["120", "120", "120", "120", "120"],
    ["Max", "Макс.", "Max", "Max", "Máx."],
    // Presets
    ["Classic", "Классика", "Klassisch", "Classique", "Clásico"],
    ["Calm", "Тихо", "Ruhig", "Calme", "Calma"],
    ["Fluffy", "Пушистый", "Flauschig", "Duveteux", "Esponjoso"],
    ["8-Bit Storm", "8-бит буря", "8-Bit-Sturm", "Tempête 8 bits", "Tormenta 8 bits"],
];

/// The word in this language. `s` is English, as written in the code.
pub fn tr(lang: usize, s: &'static str) -> &'static str {
    if lang == 0 {
        return s;
    }
    TABLE.iter().find(|row| row[0] == s).map_or(s, |row| row[lang])
}

/// The language the menu was last set to. Stored apart from the settings, so presets, saved looks and Reset All leave it alone.
pub fn load() -> usize {
    let code = fs::read_to_string(settings::path("language")).unwrap_or_default();
    CODES.iter().position(|c| *c == code.trim()).unwrap_or(0)
}

pub fn save(lang: usize) -> std::io::Result<()> {
    let file = settings::path("language");
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(file, CODES[lang])
}

const CODES: [&str; 5] = ["en", "ru", "de", "fr", "es"];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::art::{GLYPHS, slot};
    use crate::settings::{DEFS, Kind, PRESETS};

    #[test]
    fn every_setting_word_has_a_translation() {
        let known: Vec<&str> = TABLE.iter().map(|r| r[0]).collect();
        for d in DEFS {
            assert!(known.contains(&d.label), "no translation for {}", d.label);
            assert!(known.contains(&d.help), "no translation for the help of {}", d.label);
            if let Kind::Choice(names) = &d.kind {
                names.iter().for_each(|n| assert!(known.contains(n), "no translation for {n}"));
            }
        }
        for (name, _) in PRESETS {
            assert!(known.contains(name), "no translation for {name}");
        }
        for name in ["Presets", "Fall", "Look", "8-Bit", "Wind", "Piles", "Mouse", "Screen", "System"] {
            assert!(known.contains(&name), "no translation for {name}");
        }
    }

    #[test]
    fn every_letter_is_drawn_and_every_row_is_complete() {
        for row in TABLE {
            assert!(row.iter().all(|t| !t.is_empty()), "{} has an empty translation", row[0]);
            for t in &row[1..] {
                assert!(t.chars().all(|c| slot(c).is_some_and(|i| i < GLYPHS)), "no glyph for a letter of {t}");
            }
        }
    }

    #[test]
    fn a_language_is_looked_up_and_english_is_kept() {
        assert_eq!(tr(0, "Load"), "Load");
        assert_eq!(tr(1, "Load"), "Загрузить");
        assert_eq!(tr(2, "Load"), "Laden");
        assert_eq!(tr(4, "no such word"), "no such word");
    }
}
